//! The test of the command `nazarick cli`: the real binary, and the fake daemon with its
//! tools.
//!
//! Each command makes one session of MCP: `initialize`, `notifications/initialized`, then
//! `tools/list`, then `tools/call` for a call. The help and the errors of the command line
//! are the help and the errors of clap.

mod common;

use std::fs;
use std::process::Output;

use serde_json::{Value, json};

use common::*;

/// Runs `nazarick cli` on the daemon `daemon`, with the arguments `arguments` after `--url`.
fn cli(daemon: &Daemon, arguments: &[&str]) -> Output {
    let url = daemon.url();
    let mut command_line = vec!["cli", "--url", url.as_str()];
    command_line.extend(arguments);
    start(&command_line)
}

/// The stdout of an output as text.
fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// The stderr of an output as text.
fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The methods of one session that reads the tools and makes no call.
const NO_CALL: [&str; 3] = ["initialize", "notifications/initialized", "tools/list"];

#[test]
fn the_page_of_cli_is_the_help_of_clap_with_the_tools() {
    let daemon = Daemon::start_tools(Mode::Json);
    let output = cli(&daemon, &[]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(
        text.starts_with(concat!(
            "Run the tools of MCP from a command line\n\n",
            "Usage: nazarick cli [OPTIONS] [COMMAND]\n\n",
            "Commands:\n",
            "  identity     Makes the identity of an agent and gives its token\n",
            "  search       Searches the items with a lexical query\n",
            "  fail         A tool that answers an error of Nazarick\n",
            "  get_item     Reads one item\n",
            "  create_item  Makes an item\n",
        )),
        "{text}"
    );
    // The subcommand `help` of clap, and the 4 options.
    for line in [
        "  help         Print this message or the help of the given subcommand(s)\n",
        "      --url <URL>          The URL of the MCP endpoint of the daemon [default:\n",
        "      --token <TOKEN>      The token of the identity. `identity` gives it\n",
        "      --token-file <PATH>",
        "      --compact            Print the answer as JSON on one line\n",
        "  -h, --help               Print help\n",
    ] {
        assert!(text.contains(line), "no `{line}` in the page:\n{text}");
    }
    assert_eq!(stderr(&output), "");
    assert_eq!(daemon.methods(), NO_CALL);

    // `--help`, `-h` and `help` give the same page.
    for arguments in [vec!["--help"], vec!["-h"], vec!["help"]] {
        let output = cli(&daemon, &arguments);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        assert_eq!(stdout(&output), text, "{arguments:?}");
    }
}

#[test]
fn the_page_without_the_daemon() {
    // The daemon does not run: the page has its options and a note, and no tool.
    let port = closed_port();
    let url = format!("http://127.0.0.1:{port}/mcp");
    for arguments in [vec!["--help"], vec![], vec!["help", "search"]] {
        let mut line = vec!["cli", "--url", url.as_str()];
        line.extend(arguments.iter().copied());
        let output = start(&line);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}");
        assert_eq!(stderr(&output), "");
        let text = stdout(&output);
        assert!(
            text.starts_with(concat!(
                "Run the tools of MCP from a command line\n\n",
                "Usage: nazarick cli [OPTIONS]\n\n",
                "Options:\n",
            )),
            "{text}"
        );
        assert!(
            text.contains(&format!(
                "The daemon is not reachable (nothing answers at {url})"
            )),
            "{text}"
        );
        assert!(
            text.ends_with("Start it with: nazarick-ctl serve\n"),
            "{text}"
        );
        assert!(!text.contains("Commands:"), "{text}");
    }

    // A call has the error.
    let output = start(&[
        "cli", "--url", &url, "--token", "t", "identity", "--name", "a",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(
        stderr(&output).starts_with(&format!(
            "error: nazarick daemon is not reachable at {url}\nStart it with: nazarick-ctl serve"
        )),
        "{}",
        stderr(&output)
    );
}

#[test]
fn the_help_of_a_tool() {
    let daemon = Daemon::start_tools(Mode::Json);
    let output = cli(&daemon, &["help", "search"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(
        text.starts_with(concat!(
            "Searches the items with a lexical query. `query` is the text of the query.\n\n",
            "Usage: nazarick cli search [OPTIONS] --kinds <KINDS> --query <QUERY>\n\n",
            "Options:\n",
        )),
        "{text}"
    );
    for line in [
        "  --kinds <KINDS>\n",
        "  --limit <LIMIT>\n",
        "  --query <QUERY>\n",
        "  --related-to <RELATED-TO>\n",
        "  --status <STATUS>\n",
        "  --note <NOTE>\n",
        "The kinds of the items.\n",
        "The maximum number.\n",
        "-h, --help\n",
    ] {
        assert!(
            line.is_empty() || text.contains(line),
            "no `{line}` in the help:\n{text}"
        );
    }
    // The token is not an argument of the terminal, and no call goes to the daemon.
    assert!(!text.contains("--token"), "{text}");
    assert_eq!(daemon.methods(), NO_CALL);

    // The help flag of the tool gives the same text. The token is not read for it.
    let output = cli(&daemon, &["search", "--help"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), text);

    // The help flag of the binary has no effect on the words of the tool: the first step
    // keeps `--help` for the second step.
    let output = cli(&daemon, &["-h"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(stdout(&output).starts_with("Run the tools of MCP from a command line\n"));
}

#[test]
fn call() {
    let daemon = Daemon::start_tools(Mode::Json);
    let output = cli(
        &daemon,
        &[
            "--token",
            "t",
            "search",
            "--query",
            "x",
            "--kinds",
            "task,plan",
            "--limit",
            "3",
            "--related-to",
            r#"{"id": 1}"#,
            "--status",
            "active",
            "--history",
            "--note",
            "[1]",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let answer: Value = serde_json::from_str(&stdout(&output)).expect("the answer is JSON");
    assert_eq!(
        answer,
        json!({ "name": "search", "arguments": {
            "query": "x",
            "kinds": ["task", "plan"],
            "limit": 3,
            "related_to": { "id": 1 },
            "status": "active",
            "history": true,
            "note": [1],
            "token": "t"
        } })
    );
    assert_eq!(
        daemon.methods(),
        [
            "initialize",
            "notifications/initialized",
            "tools/list",
            "tools/call"
        ]
    );
    let request = &daemon.body(3);
    assert_eq!(request["id"], 3);
    assert_eq!(request["params"]["name"], "search");
    assert_eq!(request["params"]["arguments"]["token"], "t");
    assert_eq!(stderr(&output), "");
}

#[test]
fn the_forms_of_the_arguments() {
    let daemon = Daemon::start_tools(Mode::Json);
    let output = cli(
        &daemon,
        &[
            "--compact",
            "--token",
            "t",
            "search",
            "--query=x",
            "--kinds=task",
            "--related_to={\"id\": 2}",
            "--status",
            "a,b",
            "--kinds-json",
            r#"["memory"]"#,
        ],
    );
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    // The 2 forms of one property are refused by clap.
    assert_eq!(
        stderr(&output),
        "error: the argument '--kinds <KINDS>' cannot be used with '--kinds-json <KINDS-JSON>'\n",
    );

    let output = cli(
        &daemon,
        &[
            "--compact",
            "--token",
            "t",
            "search",
            "--query=x",
            "--related_to={\"id\": 2}",
            "--status",
            "a,b",
            "--kinds-json",
            r#"["memory"]"#,
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let answer: Value = serde_json::from_str(&stdout(&output)).expect("the answer is JSON");
    assert_eq!(
        answer,
        json!({ "name": "search", "arguments": {
            "query": "x",
            "kinds": ["memory"],
            "related_to": { "id": 2 },
            "status": ["a", "b"],
            "token": "t"
        } })
    );
    // `--limit` alone is not a boolean: it needs a value.
    let output = cli(
        &daemon,
        &[
            "--token", "t", "search", "--query", "x", "--kinds", "task", "--limit",
        ],
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).starts_with(
            "error: a value is required for '--limit <LIMIT>' but none was supplied\n"
        ),
        "{}",
        stderr(&output)
    );
}

#[test]
fn token_file() {
    let daemon = Daemon::start_tools(Mode::Json);
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("data").join("cli.token");
    let path = path.to_str().expect("a path in UTF-8");

    // `identity` writes the file, and prints its answer.
    let output = cli(
        &daemon,
        &[
            "--token-file",
            path,
            "identity",
            "--name",
            "a",
            "--workspace",
            "w",
            "--branch",
            "main",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(fs::read_to_string(path).unwrap(), FAKE_TOKEN);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    let answer: Value = serde_json::from_str(&stdout(&output)).expect("the answer is JSON");
    assert_eq!(answer["token"], FAKE_TOKEN);
    assert_eq!(answer["identity"]["name"], "a");
    // `identity` has no token in its arguments.
    assert!(daemon.body(3)["params"]["arguments"].get("token").is_none());

    // The next command reads the file.
    let output = cli(
        &daemon,
        &[
            "--token-file",
            path,
            "search",
            "--query",
            "x",
            "--kinds",
            "task",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let answer: Value = serde_json::from_str(&stdout(&output)).expect("the answer is JSON");
    assert_eq!(answer["arguments"]["token"], FAKE_TOKEN);
}

#[test]
fn no_token() {
    let daemon = Daemon::start_tools(Mode::Json);
    // No source of the token, and a file that is not there: the same advice. The tool needs
    // the token: its schema has `token` in `required`.
    let directory = tempfile::tempdir().expect("a temporary directory");
    let missing = directory.path().join("cli.token");
    for arguments in [
        vec!["create_item", "--kind", "memory", "--title", "T"],
        vec![
            "--token-file",
            missing.to_str().unwrap(),
            "create_item",
            "--kind",
            "memory",
            "--title",
            "T",
        ],
    ] {
        let output = cli(&daemon, &arguments);
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(
            stderr(&output),
            concat!(
                "error: no token for the tool `create_item`. Make one and keep it with:\n",
                "  nazarick cli --token-file <path> identity --name <agent> --workspace <workspace> --branch <branch>\n",
                "Or give the token with --token <token>.\n"
            )
        );
        assert!(output.stdout.is_empty());
    }
    // Each command reads the tools, because clap checks the command line. Neither makes a
    // call.
    assert_eq!(
        daemon.methods(),
        [
            "initialize",
            "notifications/initialized",
            "tools/list",
            "initialize",
            "notifications/initialized",
            "tools/list",
        ]
    );
}

#[test]
fn a_tool_of_a_read_needs_no_token() {
    // The schema of `search` and of `get_item` has no `token` in `required`.
    let daemon = Daemon::start_tools(Mode::Json);
    let output = cli(&daemon, &["search", "--query", "x", "--kinds", "task"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let request = daemon.body(3);
    assert_eq!(request["params"]["name"], "search");
    assert!(
        request["params"]["arguments"].get("token").is_none(),
        "{request}"
    );

    // A file of the token that is not there: the call has no token too.
    let daemon = Daemon::start_tools(Mode::Json);
    let missing = tempfile::tempdir()
        .expect("a temporary directory")
        .path()
        .join("cli.token");
    let output = cli(
        &daemon,
        &[
            "--token-file",
            missing.to_str().unwrap(),
            "get_item",
            "7",
            "--compact",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let request = daemon.body(3);
    assert_eq!(request["params"]["arguments"]["item"], "7");
    assert!(
        request["params"]["arguments"].get("token").is_none(),
        "{request}"
    );

    // A source of the token that is there is sent.
    let daemon = Daemon::start_tools(Mode::Json);
    cli(
        &daemon,
        &["--token", "t", "search", "--query", "x", "--kinds", "task"],
    );
    assert_eq!(daemon.body(3)["params"]["arguments"]["token"], "t");

    // A file that is there and that has no token is an error on a tool of a read too.
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("cli.token");
    fs::write(&path, "not a token").unwrap();
    let output = cli(
        &daemon,
        &[
            "--token-file",
            path.to_str().unwrap(),
            "search",
            "--query",
            "x",
            "--kinds",
            "task",
        ],
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stderr(&output),
        format!("error: the token file {} has no token\n", path.display())
    );
}

#[test]
fn bad_token_file() {
    let daemon = Daemon::start_tools(Mode::Json);
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("cli.token");
    let content = "SECRET-content-of-a-file";
    fs::write(&path, content).unwrap();
    let output = cli(&daemon, &["--token-file", path.to_str().unwrap(), "fail"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stderr(&output),
        format!("error: the token file {} has no token\n", path.display())
    );
    let output_text = stdout(&output);
    assert!(!output_text.contains("SECRET") && !stderr(&output).contains("SECRET"));
    assert_eq!(daemon.methods(), NO_CALL);
}

#[test]
fn error_of_a_tool() {
    let daemon = Daemon::start_tools(Mode::Json);
    let output = cli(&daemon, &["--token", "t", "fail"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        stderr(&output),
        concat!(
            "error: unauthorized: Unauthorized: unknown\n",
            "{\"reason\":\"unknown\"}\n",
            "Make a new token with: nazarick cli --token-file <path> identity --name <agent> --workspace <workspace> --branch <branch>\n"
        )
    );
    assert_eq!(daemon.body(3)["params"]["arguments"]["token"], "t");
}

#[test]
fn the_usage_errors_are_the_errors_of_clap() {
    let daemon = Daemon::start_tools(Mode::Json);
    // The token is read after clap: each error here needs no token.
    for (arguments, message) in [
        // An unknown tool.
        (vec!["nope"], "error: unrecognized subcommand 'nope'\n"),
        // An unknown argument, a missing argument, and a word with no `--`.
        (
            vec!["search", "--query", "x", "--kind", "task"],
            "error: unexpected argument '--kind' found\n\
             the tool `search` takes no value without an option. Its arguments: nazarick cli \
             help search\n",
        ),
        (
            vec!["search", "--query", "x"],
            "error: the following required arguments were not provided:\n  --kinds <KINDS>\n",
        ),
        (
            vec!["search", "--query", "x", "--kinds", "task", "paragraph"],
            "error: unexpected argument 'paragraph' found\n\
             the tool `search` takes no value without an option. Its arguments: nazarick cli \
             help search\n",
        ),
        // An unknown option before the tool, and an option after the tool that is not
        // one of the 4 options of `cli`.
        (
            vec!["--no-such-option", "search"],
            "error: unexpected argument '--no-such-option' found\n",
        ),
        (
            vec!["search", "--query", "x", "--kinds", "task", "--json"],
            "error: unexpected argument '--json' found\n\
             the tool `search` takes no value without an option. Its arguments: nazarick cli \
             help search\n",
        ),
        // The help of a tool that is not there.
        (
            vec!["help", "nope"],
            "error: unrecognized subcommand 'nope'\n",
        ),
    ] {
        let output = cli(&daemon, &arguments);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}");
        assert!(output.stdout.is_empty(), "{arguments:?}");
        assert_eq!(stderr(&output), message, "{arguments:?}");
    }
    // None makes a call.
    assert!(
        !daemon.methods().contains(&"tools/call".to_string()),
        "a call went to the daemon: {:?}",
        daemon.methods()
    );
}

#[test]
fn the_advice_of_an_unknown_argument_names_the_arguments_of_the_tool() {
    // An unknown option and a word with no `--`: the second line gives the arguments of the
    // tool, and the first line is the message of clap.
    for (arguments, argument) in [
        (vec!["search", "--query", "x", "--kind", "task"], "--kind"),
        (
            vec!["search", "--query", "x", "--kinds", "task", "paragraph"],
            "paragraph",
        ),
    ] {
        let daemon = Daemon::start_tools(Mode::Json);
        let output = cli(&daemon, &arguments);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}");
        assert!(
            stdout(&output).is_empty(),
            "{arguments:?}: {}",
            stdout(&output)
        );
        assert_eq!(
            stderr(&output),
            format!(
                "error: unexpected argument '{argument}' found\n\
                 the tool `search` takes no value without an option. Its arguments: nazarick \
                 cli help search\n"
            ),
            "{arguments:?}"
        );
        assert_eq!(daemon.methods(), NO_CALL);
    }
}

#[test]
fn the_4_options_are_correct_after_the_tool() {
    let daemon = Daemon::start_tools(Mode::Json);
    // `--compact` alone after the arguments of the tool.
    let output = cli(
        &daemon,
        &[
            "--token",
            "t",
            "search",
            "--query",
            "x",
            "--kinds",
            "task",
            "--compact",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        format!(
            "{}\n",
            json!({ "name": "search", "arguments": {
                "query": "x", "kinds": ["task"], "token": "t"
            } })
        )
    );
    // The token after the tool, in the 2 forms.
    for token in [vec!["--token", "t2"], vec!["--token=t2"]] {
        let mut arguments = vec!["search", "--query", "x", "--kinds", "task"];
        arguments.extend(token);
        let output = cli(&daemon, &arguments);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        let answer: Value = serde_json::from_str(&stdout(&output)).expect("the answer is JSON");
        assert_eq!(answer["arguments"]["token"], "t2", "{arguments:?}");
    }
    // The URL after the tool replaces the URL before the tool: the first URL is a port
    // that nobody listens on, and the call reaches this daemon.
    let url = daemon.url();
    let output = start(&[
        "cli",
        "--url",
        "http://127.0.0.1:1/mcp",
        "--token",
        "t",
        "search",
        "--query",
        "x",
        "--kinds",
        "task",
        "--url",
        &url,
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    // The option that comes again replaces its value: the token `t2` is on the daemon.
    let output = cli(
        &daemon,
        &[
            "--token", "t", "search", "--query", "x", "--kinds", "task", "--token", "t2",
        ],
    );
    let answer: Value = serde_json::from_str(&stdout(&output)).expect("the answer is JSON");
    assert_eq!(answer["arguments"]["token"], "t2");
}

#[test]
fn the_errors_of_the_4_options_after_the_tool() {
    let daemon = Daemon::start_tools(Mode::Json);
    // An option with no value.
    let output = cli(
        &daemon,
        &[
            "--token", "t", "search", "--query", "x", "--kinds", "task", "--url",
        ],
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stderr(&output),
        "error: the argument '--url' needs a value\n"
    );
    // The 2 sources of the token, one before the tool and one after.
    let output = cli(
        &daemon,
        &[
            "--token",
            "t",
            "search",
            "--query",
            "x",
            "--kinds",
            "task",
            "--token-file",
            "p",
        ],
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stderr(&output),
        "error: the argument '--token <TOKEN>' cannot be used with '--token-file <PATH>'\n"
    );
    // The errors come before the session: no request goes to the daemon.
    assert!(daemon.requests().is_empty());
}

#[test]
fn the_subject_of_a_tool_is_correct_without_its_option() {
    let daemon = Daemon::start_tools(Mode::Json);
    for subject in [vec!["7"], vec!["--item", "7"]] {
        let mut arguments = vec!["--token", "t", "get_item"];
        arguments.extend(subject);
        arguments.extend(["--history"]);
        let output = cli(&daemon, &arguments);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        assert_eq!(
            daemon.body(3)["params"]["arguments"],
            json!({ "item": "7", "history": true, "token": "t" }),
            "{arguments:?}"
        );
    }
    // The subject is absent: the error names the option. The subject comes twice: the two
    // forms are in conflict.
    let output = cli(&daemon, &["--token", "t", "get_item", "--history"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stderr(&output),
        "error: the following required arguments were not provided:\n  --item <ITEM>\n"
    );
    let output = cli(&daemon, &["--token", "t", "get_item", "7", "--item", "8"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).starts_with("error: the argument '[ITEM]' cannot be used with"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn the_argument_project_of_a_read_goes_to_the_daemon() {
    let daemon = Daemon::start_tools(Mode::Json);

    // The subject is the slug, and `--project` comes after it.
    let output = cli(
        &daemon,
        &[
            "--token",
            "t",
            "get_item",
            "todo-list",
            "--project",
            "sample_app",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        daemon.body(3)["params"]["arguments"],
        json!({ "item": "todo-list", "project": "sample_app", "token": "t" })
    );

    // Without `--project`, the arguments have no `project`.
    let output = cli(&daemon, &["--token", "t", "get_item", "todo-list"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        daemon.body(7)["params"]["arguments"],
        json!({ "item": "todo-list", "token": "t" })
    );
}

#[test]
fn the_page_of_create_item_comes_from_a_file_or_from_the_standard_input() {
    let daemon = Daemon::start_tools(Mode::Json);
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("page.md");
    fs::write(&path, "# Title\n\nThe page.\n").expect("the file of the page");
    let path = path.to_str().expect("a path in UTF-8");
    /// The command line of `create_item` with `markdown` on the page `t`.
    fn arguments<'a>(t: &'a str, markdown: &'a str) -> Vec<&'a str> {
        vec![
            "--token",
            t,
            "create_item",
            "--kind",
            "memory",
            "--title",
            "T",
            "--markdown",
            markdown,
        ]
    }

    for (markdown, expected) in [
        (format!("@{path}"), "# Title\n\nThe page.\n".to_string()),
        (
            "The page itself.".to_string(),
            "The page itself.".to_string(),
        ),
    ] {
        let output = cli(&daemon, &arguments("t", &markdown));
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        let answer: Value = serde_json::from_str(&stdout(&output)).expect("the answer is JSON");
        assert_eq!(answer["arguments"]["markdown"], expected, "{markdown}");
    }
    // `@-` is the standard input.
    let url = daemon.url();
    let mut line = vec!["cli", "--url", &url];
    line.extend(arguments("t", "@-"));
    let output = common::start_with_input(&line, "# From stdin\n");
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let answer: Value = serde_json::from_str(&stdout(&output)).expect("the answer is JSON");
    assert_eq!(answer["arguments"]["markdown"], "# From stdin\n");
    // A file that is not there: the error names the argument and the file.
    let output = cli(&daemon, &arguments("t", "@no-such-file.md"));
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).starts_with(
            "error: the argument `--markdown` of `create_item`: cannot read `no-such-file.md`: "
        ),
        "{}",
        stderr(&output)
    );
    // The help of the argument gives the form.
    let output = cli(&daemon, &["help", "create_item"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(
        stdout(&output).contains("A value that starts with @ is a file. @- is the standard input."),
        "{}",
        stdout(&output)
    );
}

#[test]
fn a_reader_that_closes_stdout_gives_the_exit_code_0() {
    let daemon = Daemon::start_tools(Mode::Json);
    // The fake tool `get_item` gives its arguments back: the answer has the text of 100,000
    // letters, more than the buffer of a pipe. Thus the binary can not write all of it
    // before the reader closes.
    let text = "x".repeat(100_000);
    let output = start_with_closed_stdout(&[
        "cli",
        "--url",
        &daemon.url(),
        "--token",
        "t",
        "get_item",
        "--item",
        &text,
    ]);

    // The reader got what it wanted: no panic, no message, and the exit code 0.
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
    assert!(output.stdout.is_empty());
}

#[test]
fn unreachable() {
    let port = closed_port();
    let url = format!("http://127.0.0.1:{port}/mcp");
    let output = start(&["cli", "--url", &url, "--token", "t", "whoami"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        stderr(&output),
        format!(
            "error: nazarick daemon is not reachable at {url}\nStart it with: nazarick-ctl serve\n"
        )
    );
}

#[test]
fn cli_reads_no_environment() {
    let daemon = Daemon::start_tools(Mode::Json);
    let output = start_with(
        &[
            "cli",
            "--url",
            &daemon.url(),
            "create_item",
            "--kind",
            "memory",
            "--title",
            "T",
        ],
        &[("NAZARICK_TOKEN", "t"), ("NAZARICK_CONFIG", "no-file")],
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).starts_with("error: no token for the tool `create_item`"),
        "{}",
        stderr(&output)
    );
    assert_eq!(daemon.methods(), NO_CALL);
}

#[test]
fn the_session_reads_sse_and_survives_a_restart() {
    // The daemon answers with a stream of SSE.
    let daemon = Daemon::start_tools(Mode::Sse);
    let output = cli(&daemon, &[]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(stdout(&output).contains("Commands:\n  identity"));

    // The daemon lost the first session at `tools/list`: the exchange makes a session
    // again, sends `tools/list` again, then the call goes with the new session.
    let daemon = Daemon::start_tools(Mode::Restart);
    let output = cli(
        &daemon,
        &["--token", "t", "search", "--query", "x", "--kinds", "task"],
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        daemon.methods(),
        [
            "initialize",
            "notifications/initialized",
            "tools/list",
            "initialize",
            "notifications/initialized",
            "tools/list",
            "tools/call",
        ]
    );
    let requests = daemon.requests();
    assert_eq!(requests[2].session.as_deref(), Some(SESSION_1));
    assert_eq!(requests[5].session.as_deref(), Some(SESSION_2));
    assert_eq!(requests[6].session.as_deref(), Some(SESSION_2));
}

#[test]
fn the_errors_of_the_command_line() {
    // The 2 sources of the token together are a usage error of clap, before the daemon.
    let daemon = Daemon::start_tools(Mode::Json);
    let output = cli(&daemon, &["--token", "t", "--token-file", "p"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).starts_with("error: the argument '--token <TOKEN>' cannot be used with"),
        "{}",
        stderr(&output)
    );
    assert!(daemon.requests().is_empty(), "a request went to the daemon");
}

/// Runs `nazarick load-skill` on the daemon `daemon`, with the arguments `arguments` after
/// `--url`.
fn load_skill(daemon: &Daemon, arguments: &[&str]) -> Output {
    let url = daemon.url();
    let mut command_line = vec!["load-skill", "--url", url.as_str()];
    command_line.extend(arguments);
    start(&command_line)
}

/// The methods of the session of `load-skill`: its command line is fixed, thus the command
/// sends no `tools/list`.
const ONE_CALL: [&str; 3] = ["initialize", "notifications/initialized", "tools/call"];

#[test]
fn load_skill_prints_the_page_and_nothing_else() {
    let daemon = Daemon::start_tools(Mode::Json);
    let output = load_skill(&daemon, &["mitts"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    // Only the page: no JSON, no row of the item, and no marker line.
    assert_eq!(stdout(&output), SKILL_PAGE);
    assert_eq!(stderr(&output), "");
    assert_eq!(daemon.methods(), ONE_CALL);
    let request = daemon.body(2);
    assert_eq!(request["params"]["name"], "load_skill");
    assert_eq!(
        request["params"]["arguments"],
        json!({ "skill": "mitts" }),
        "{request}"
    );
}

#[test]
fn load_skill_sends_the_token_and_the_project() {
    let daemon = Daemon::start_tools(Mode::Json);
    let output = load_skill(&daemon, &["--token", "t", "--project", "nazarick", "mitts"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), SKILL_PAGE);
    assert_eq!(
        daemon.body(2)["params"]["arguments"],
        json!({ "skill": "mitts", "project": "nazarick", "token": "t" })
    );

    // A file of the token that is not there: the call has no token.
    let daemon = Daemon::start_tools(Mode::Json);
    let missing = tempfile::tempdir()
        .expect("a temporary directory")
        .path()
        .join("cli.token");
    let output = load_skill(
        &daemon,
        &["--token-file", missing.to_str().unwrap(), "mitts"],
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        daemon.body(2)["params"]["arguments"],
        json!({ "skill": "mitts" })
    );

    // A file that is there: its token is sent.
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("cli.token");
    fs::write(&path, FAKE_TOKEN).unwrap();
    let output = load_skill(&daemon, &["--token-file", path.to_str().unwrap(), "mitts"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        daemon.body(5)["params"]["arguments"],
        json!({ "skill": "mitts", "token": FAKE_TOKEN })
    );
}

#[test]
fn load_skill_prints_the_error_of_the_tool() {
    let daemon = Daemon::start_tools(Mode::Json);
    let output = load_skill(&daemon, &["no-such-skill"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    // The details are a JSON object: its keys are in the alphabetical order.
    assert_eq!(
        stderr(&output),
        concat!(
            "error: not_found: skill not found: no-such-skill\n",
            "{\"id\":\"no-such-skill\",\"what\":\"skill\"}\n",
        )
    );
}

#[test]
fn load_skill_with_no_daemon() {
    let port = closed_port();
    let url = format!("http://127.0.0.1:{port}/mcp");
    let output = start(&["load-skill", "--url", &url, "mitts"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        stderr(&output),
        format!(
            "error: nazarick daemon is not reachable at {url}\nStart it with: nazarick-ctl serve\n"
        )
    );
}

#[test]
fn a_reader_that_closes_stdout_gives_the_exit_code_0_for_load_skill() {
    let daemon = Daemon::start_tools(Mode::Json);
    // The page of the slug `long` has more letters than the buffer of a pipe.
    let output = start_with_closed_stdout(&["load-skill", "--url", &daemon.url(), "long"]);
    // The reader got what it wanted: no message, and the exit code 0.
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
    assert!(output.stdout.is_empty());
}

#[test]
fn the_usage_errors_of_load_skill() {
    let daemon = Daemon::start_tools(Mode::Json);
    for (arguments, message) in [
        // No slug.
        (
            vec![],
            "error: the following required arguments were not provided",
        ),
        // The 2 sources of the token together.
        (
            vec!["--token", "t", "--token-file", "p", "mitts"],
            "error: the argument '--token <TOKEN>' cannot be used with",
        ),
        // `--compact` is an option of `cli`, not of `load-skill`.
        (
            vec!["--compact", "mitts"],
            "error: unexpected argument '--compact' found",
        ),
    ] {
        let output = load_skill(&daemon, &arguments);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}");
        assert!(output.stdout.is_empty(), "{arguments:?}");
        assert!(
            stderr(&output).starts_with(message),
            "{arguments:?}: {}",
            stderr(&output)
        );
    }
    // The errors come before the session: no request goes to the daemon.
    assert!(daemon.requests().is_empty());
    // The help goes to stdout, with the exit code 0.
    let output = load_skill(&daemon, &["--help"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stderr(&output), "");
    assert!(
        stdout(&output).contains("Usage: nazarick load-skill [OPTIONS] <SLUG>"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn load_skill_with_a_file_that_has_no_token() {
    let daemon = Daemon::start_tools(Mode::Json);
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("cli.token");
    fs::write(&path, "not a token").unwrap();
    let output = load_skill(&daemon, &["--token-file", path.to_str().unwrap(), "mitts"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        stderr(&output),
        format!("error: the token file {} has no token\n", path.display())
    );
    // The token is read before the session: no request goes to the daemon.
    assert!(daemon.requests().is_empty());
}
