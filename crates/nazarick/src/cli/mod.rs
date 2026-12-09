//! The command `nazarick cli`: the tools of MCP on a command line, for an agent that cannot
//! use MCP.
//!
//! The command line has 2 steps. First clap reads the 4 options of `cli` (in `main.rs`). The
//! 4 options are correct at any position: [`hoist`] moves the ones that come after the tool
//! to the flags. Then the command has one session of MCP: `tools/list` gives the schemas of
//! the tools, and [`tools`] builds the command of clap with one subcommand per tool. clap
//! reads the rest of the command line, and it prints the help: `nazarick cli --help` lists
//! the tools, and `nazarick cli <tool> --help` lists the arguments of a tool. Then
//! `tools/call` sends the call. The command reads no config file and no environment variable.

mod args;
mod output;
pub(crate) mod session;
mod token;
mod tools;

use std::ffi::OsString;
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::process::ExitCode;

use serde_json::{Value, json};

use crate::CliFlags;
use session::{Session, SessionError};

/// The arguments of the subcommand `cli` after the first step.
pub(crate) struct Options {
    /// The 4 options of `cli`.
    pub flags: CliFlags,
    /// The tool and its arguments, or `help <tool>` or `--help`.
    pub words: Vec<OsString>,
}

/// An error of the command. A help of clap is an error of clap too: it goes to stdout, and
/// the exit code is 0.
pub(crate) enum Error {
    /// An error of Nazarick or of the command: `error: <message>` on stderr.
    Message(String),
    /// An error of clap: the help, or a usage error.
    Clap(clap::Error),
    /// The page of the help without the tools, because the daemon does not run. It goes to
    /// stdout, and the exit code is 1.
    HelpWithoutDaemon(clap::Error),
    /// The reader of stdout closed it, for example `nazarick cli list_items | head`. The
    /// reader got what it wanted, so this is not a failure: the exit code is 0.
    ClosedPipe,
}

/// Runs the command `cli`. A usage error has the form of the errors of the binary:
/// `error: <message>` on stderr, with the exit code 1.
pub(crate) fn run(options: Options) -> ExitCode {
    match execute(&options) {
        Ok(()) => ExitCode::SUCCESS,
        // The reader of stdout closed it: it got what it wanted.
        Err(Error::ClosedPipe) => ExitCode::SUCCESS,
        Err(Error::Clap(error)) if !error.use_stderr() => error.exit(),
        Err(Error::Clap(error)) => {
            eprintln!("error: {}", tools::message(&error));
            ExitCode::FAILURE
        }
        Err(Error::Message(message)) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
        Err(Error::HelpWithoutDaemon(error)) => {
            error.print().ok();
            ExitCode::FAILURE
        }
    }
}

fn execute(options: &Options) -> Result<(), Error> {
    // The 4 options are correct at any position: the ones after the name of the tool go to
    // the flags before the second step.
    let mut flags = options.flags.clone();
    let mut words = utf8(&options.words).map_err(Error::Message)?;
    hoist(&mut words, &mut flags)?;
    let flags = &flags;
    let url = &flags.url;

    // The session: the schemas of the tools are necessary for the help and for a call.
    let mut session = match Session::open(url) {
        Ok(session) => session,
        // The help shows its page without the tools. A call has the error.
        Err(SessionError::Unreachable) if is_help(&words) => {
            return Err(Error::HelpWithoutDaemon(tools::help(
                &[],
                Some(&format!(
                    "The daemon is not reachable (nothing answers at {url}), so this page has \
                     no tool.\nStart it with: nazarick-ctl serve"
                )),
            )));
        }
        Err(error) => return Err(Error::Message(session_error(&error, url))),
    };
    let listed = session
        .request("tools/list", json!({}))
        .map_err(|error| Error::Message(session_error(&error, url)))?;
    let tools = listed["tools"].as_array().cloned().unwrap_or_default();
    if words.is_empty() {
        // The help of `cli`: the options and the list of the tools.
        return Err(Error::Clap(tools::help(&tools, None)));
    }

    // The second step: clap reads the 4 options again, then the tool and its arguments.
    let mut command_line: Vec<OsString> = vec![OsString::from("nazarick cli")];
    command_line.extend(flags.argv());
    command_line.extend(words.iter().map(OsString::from));
    let command = tools::command(&tools, None);
    let matches = command
        .try_get_matches_from(command_line)
        .map_err(|error| parse_error(error, &words, &tools))?;
    let Some((name, arguments_of_the_tool)) = matches.subcommand() else {
        return Err(Error::Message(
            "give the name of a tool. The list: nazarick cli --help".to_string(),
        ));
    };
    // Each tool is a subcommand of clap: it refuses an unknown name before this point. The
    // subcommand `help` of clap comes here when its argument is not a tool.
    let tool = tools
        .iter()
        .find(|tool| tool["name"] == name)
        .ok_or_else(|| unknown_tool(name))?;

    // The token is read after clap accepted the command line.
    let token = token(tool, flags).map_err(Error::Message)?;
    let mut arguments = args::from_matches(arguments_of_the_tool, tool).map_err(Error::Message)?;
    if let Some(token) = &token {
        arguments.insert("token".to_string(), json!(token));
    }
    let params = json!({ "name": name, "arguments": arguments });
    let result = session
        .request("tools/call", params)
        .map_err(|error| Error::Message(session_error(&error, url)))?;
    if result["isError"].as_bool() == Some(true) {
        return Err(Error::Message(tool_error(&result)));
    }
    if name == "identity"
        && let Some(path) = &flags.token_file
    {
        let token = result["structuredContent"]["token"]
            .as_str()
            .ok_or_else(|| "the answer of `identity` has no token".to_string())
            .map_err(Error::Message)?;
        token::write(path, token).map_err(Error::Message)?;
    }
    let answer = match &result["structuredContent"] {
        value if !value.is_null() => value.clone(),
        _ => result["content"].clone(),
    };
    write_answer(
        &mut std::io::stdout().lock(),
        &output::answer(&answer, flags.compact),
    )
}

/// Writes the answer on `out`, then flushes `out`. The result is [`Error::ClosedPipe`] when
/// the reader of stdout closed it, and a message for each other error of the write. The
/// command `load-skill` uses it to print the page of a skill.
pub(crate) fn write_answer(out: &mut dyn Write, text: &str) -> Result<(), Error> {
    out.write_all(text.as_bytes())
        .and_then(|()| out.flush())
        .map_err(|error| {
            if error.kind() == ErrorKind::BrokenPipe {
                Error::ClosedPipe
            } else {
                Error::Message(format!("cannot write the answer on stdout: {error}"))
            }
        })
}

fn utf8(words: &[OsString]) -> Result<Vec<String>, String> {
    words
        .iter()
        .map(|word| {
            word.to_str()
                .map(str::to_string)
                .ok_or_else(|| "an argument is not UTF-8".to_string())
        })
        .collect()
}

/// The option of `cli` that `word` names, with its value when `word` has the form
/// `--name=value`.
fn option(word: &str) -> Option<(&'static str, Option<String>)> {
    ["--url", "--token", "--token-file", "--compact"]
        .into_iter()
        .find_map(|name| {
            if word == name {
                Some((name, None))
            } else {
                word.strip_prefix(&format!("{name}="))
                    .map(|value| (name, Some(value.to_string())))
            }
        })
}

/// Moves the 4 options of `cli` that come after the name of the tool to `flags`. `--compact`
/// sets `compact`. `--url`, `--token` and `--token-file` take the next word as their value,
/// or the value after `=`. The function removes each option that it reads from `words`. An
/// option that comes again replaces its value. The two sources of the token together are an
/// error, as in the first step of clap.
///
/// A value of a tool argument that is exactly one of the 4 names is then not possible.
fn hoist(words: &mut Vec<String>, flags: &mut CliFlags) -> Result<(), Error> {
    let mut kept = Vec::with_capacity(words.len());
    let mut index = 0;
    while let Some(word) = words.get(index) {
        let Some((name, value)) = option(word) else {
            kept.push(word.clone());
            index += 1;
            continue;
        };
        let value = match value {
            Some(value) => {
                index += 1;
                value
            }
            None if name == "--compact" => {
                flags.compact = true;
                index += 1;
                continue;
            }
            None => {
                let value = words.get(index + 1).ok_or_else(|| {
                    Error::Message(format!("the argument '{name}' needs a value"))
                })?;
                index += 2;
                value.clone()
            }
        };
        match name {
            "--url" => flags.url = value,
            "--token" => flags.token = Some(value),
            _ => flags.token_file = Some(std::path::PathBuf::from(value)),
        }
    }
    *words = kept;
    if flags.token.is_some() && flags.token_file.is_some() {
        return Err(Error::Message(
            "the argument '--token <TOKEN>' cannot be used with '--token-file <PATH>'".to_string(),
        ));
    }
    Ok(())
}

/// The error of clap for the command line of a tool. An argument that the tool does not
/// have gets the advice that gives the arguments of the tool. The first word must be the
/// name of one of the `tools`: an unknown option before the tool stays in the words, and it
/// is not a name of a tool.
fn parse_error(error: clap::Error, words: &[String], tools: &[Value]) -> Error {
    let is_tool = |word: &str| tools.iter().any(|tool| tool["name"] == word);
    match words.first() {
        Some(tool)
            if tool != "help"
                && is_tool(tool)
                && error.kind() == clap::error::ErrorKind::UnknownArgument =>
        {
            Error::Message(tools::unknown_argument_message(&error, tool))
        }
        _ => Error::Clap(error),
    }
}

/// The token of the call: `--token`, or the file of `--token-file`.
///
/// A tool whose schema has `token` in `required` ([`tools::needs_token`]) needs the token:
/// when the two sources are absent, the error is the advice to make an identity. On each other
/// tool (a tool of a read), the token is optional: the call sends it when a source gives one,
/// and sends no token when the file of `--token-file` is not there. A file that is there and
/// that has no token is an error in the two cases.
fn token(tool: &Value, flags: &CliFlags) -> Result<Option<String>, String> {
    let name = tool["name"].as_str().unwrap_or_default();
    if name == "identity" {
        return Ok(None);
    }
    if let Some(token) = &flags.token {
        return Ok(Some(token.clone()));
    }
    if tools::needs_token(tool) {
        // The tool needs the token: a file that is not there gives the advice to make an
        // identity, as when no source is there.
        return match flags.token_file.as_deref() {
            Some(path) => match token::read(path) {
                Ok(token) => Ok(Some(token)),
                // The file is there, but it has no token, or the command cannot read it.
                Err(error) if path.exists() => Err(error),
                Err(_) => Err(no_token(name)),
            },
            None => Err(no_token(name)),
        };
    }
    read_token(flags.token.as_deref(), flags.token_file.as_deref())
}

/// The token of a call that needs no token: `--token`, or the file of `--token-file` that is
/// there. No source, and a file that is not there, give `None`: the call has no token. A file
/// that is there and that has no token is an error. `nazarick load-skill` uses the same rule.
pub(crate) fn read_token(
    token: Option<&str>,
    token_file: Option<&Path>,
) -> Result<Option<String>, String> {
    if let Some(token) = token {
        return Ok(Some(token.to_string()));
    }
    match token_file {
        Some(path) => match token::read(path) {
            Ok(token) => Ok(Some(token)),
            // The file is not there: the call goes on with no token.
            Err(_) if !path.exists() => Ok(None),
            Err(error) => Err(error),
        },
        None => Ok(None),
    }
}

fn no_token(name: &str) -> String {
    format!(
        "no token for the tool `{name}`. Make one and keep it with:\n  \
         nazarick cli --token-file <path> identity --name <agent> --workspace <workspace> \
         --branch <branch>\nOr give the token with --token <token>."
    )
}

/// `true` when the words ask for the help of `cli` and not for a call: no word, `--help`,
/// `-h`, or the subcommand `help` of clap. Then the page is possible without the daemon.
fn is_help(words: &[String]) -> bool {
    match words {
        [] => true,
        [word] => word == "--help" || word == "-h",
        [word, ..] => word == "help",
    }
}

fn unknown_tool(name: &str) -> Error {
    Error::Message(format!(
        "`{name}` is not a tool of MCP. The list: nazarick cli --help"
    ))
}

/// The text of an error of a tool: `{code}: {message}`, then the details, then the advice
/// for `unauthorized`.
pub(crate) fn tool_error(result: &Value) -> String {
    let error = &result["structuredContent"]["error"];
    let code = error["code"].as_str().unwrap_or("internal");
    let message = error["message"]
        .as_str()
        .unwrap_or("the tool answered an error");
    let mut text = format!("{code}: {message}");
    let details = &error["details"];
    if !details.is_null() && details != &json!({}) && details != &json!([]) {
        text.push_str(&format!(
            "\n{}",
            serde_json::to_string(details).unwrap_or_default()
        ));
    }
    if code == "unauthorized" {
        text.push_str(
            "\nMake a new token with: nazarick cli --token-file <path> identity --name <agent> \
             --workspace <workspace> --branch <branch>",
        );
    }
    text
}

/// The text of an error of the session.
pub(crate) fn session_error(error: &SessionError, url: &str) -> String {
    match error {
        SessionError::Unreachable => {
            format!("nazarick daemon is not reachable at {url}\nStart it with: nazarick-ctl serve")
        }
        SessionError::Transport(text) | SessionError::Protocol(text) => text.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flags(token: Option<&str>, token_file: Option<&str>) -> CliFlags {
        CliFlags {
            url: "http://127.0.0.1:1/mcp".to_string(),
            token: token.map(str::to_string),
            token_file: token_file.map(std::path::PathBuf::from),
            compact: false,
        }
    }

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    /// The schema of a tool with the name `name` and with the token `required` or not.
    fn tool(name: &str, required: bool) -> Value {
        let mut tool = json!({ "name": name, "inputSchema": { "type": "object" } });
        if required {
            tool["inputSchema"]["required"] = json!(["token"]);
        }
        tool
    }

    #[test]
    fn the_token_comes_from_the_option_then_from_the_file() {
        let search = tool("search", true);
        let with_option = flags(Some("t"), Some("no-file"));
        assert_eq!(token(&search, &with_option).unwrap(), Some("t".to_string()));
        assert_eq!(
            token(&tool("identity", false), &flags(None, None)).unwrap(),
            None
        );
        let error = token(&search, &flags(None, None)).unwrap_err();
        assert!(
            error.starts_with("no token for the tool `search`"),
            "{error}"
        );
        let error = token(&search, &flags(None, Some("no-file"))).unwrap_err();
        assert!(
            error.starts_with("no token for the tool `search`"),
            "{error}"
        );
    }

    #[test]
    fn the_token_of_a_tool_of_a_read_is_optional() {
        // The schema has no `token` in `required`: the token is optional.
        let read = tool("get_item", false);
        // No source: the call has no token.
        assert_eq!(token(&read, &flags(None, None)).unwrap(), None);
        // A file that is not there: the call has no token.
        assert_eq!(token(&read, &flags(None, Some("no-file"))).unwrap(), None);
        // `--token` is sent.
        assert_eq!(
            token(&read, &flags(Some("t"), None)).unwrap(),
            Some("t".to_string())
        );
        // A file that is there and that has no token is an error.
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("cli.token");
        std::fs::write(&path, "not a token").unwrap();
        let error = token(&read, &flags(None, Some(path.to_str().unwrap()))).unwrap_err();
        assert!(
            error.starts_with(&format!("the token file {} has no token", path.display())),
            "{error}"
        );
        // A file that is there and that has a token is sent.
        std::fs::write(&path, "0123456789-ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcdQ").unwrap();
        assert_eq!(
            token(&read, &flags(None, Some(path.to_str().unwrap()))).unwrap(),
            Some("0123456789-ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcdQ".to_string())
        );
    }

    #[test]
    fn read_token_gives_the_token_of_the_2_sources_and_nothing_without_them() {
        // The 2 sources and no source.
        assert_eq!(read_token(Some("t"), None).unwrap(), Some("t".to_string()));
        assert_eq!(read_token(None, None).unwrap(), None);
        // A file that is not there: no token.
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("cli.token");
        assert_eq!(read_token(None, Some(&path)).unwrap(), None);
        // A file that is there and that has a token.
        std::fs::write(&path, "0123456789-ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcdQ").unwrap();
        assert_eq!(
            read_token(None, Some(&path)).unwrap(),
            Some("0123456789-ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcdQ".to_string())
        );
        // A file that is there and that has no token: an error.
        std::fs::write(&path, "not a token").unwrap();
        let error = read_token(None, Some(&path)).unwrap_err();
        assert!(
            error.starts_with(&format!("the token file {} has no token", path.display())),
            "{error}"
        );
    }

    /// A writer that refuses each write with an error of the kind `0`.
    struct Refuses(ErrorKind);

    impl Write for Refuses {
        fn write(&mut self, _buffer: &[u8]) -> std::io::Result<usize> {
            Err(self.0.into())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn the_answer_goes_to_the_writer() {
        let mut out = Vec::new();
        match write_answer(&mut out, "{\"a\": 1}") {
            Ok(()) => {}
            Err(_) => panic!("the write on a vector is a success"),
        }
        assert_eq!(out, b"{\"a\": 1}");
    }

    #[test]
    fn a_closed_pipe_is_not_a_failure() {
        let result = write_answer(&mut Refuses(ErrorKind::BrokenPipe), "text");
        assert!(matches!(result, Err(Error::ClosedPipe)));
    }

    #[test]
    fn another_error_of_the_write_is_a_message() {
        let result = write_answer(&mut Refuses(ErrorKind::PermissionDenied), "text");
        match result {
            Err(Error::Message(message)) => assert_eq!(
                message,
                format!(
                    "cannot write the answer on stdout: {}",
                    ErrorKind::PermissionDenied
                )
            ),
            _ => panic!("the error of the write is not a message"),
        }
    }

    #[test]
    fn the_words_that_ask_for_the_help() {
        for help in [
            words(&[]),
            words(&["--help"]),
            words(&["-h"]),
            words(&["help", "search"]),
        ] {
            assert!(is_help(&help), "{help:?}");
        }
        for call in [
            words(&["search", "--help"]),
            words(&["--token", "t", "search"]),
            words(&["--no-such-option", "search"]),
            words(&["identity"]),
        ] {
            assert!(!is_help(&call), "{call:?}");
        }
    }

    #[test]
    fn the_text_of_an_error_of_a_tool() {
        let result = json!({ "structuredContent": { "error": {
            "code": "not_found", "message": "item not found: 9", "details": { "id": 9 }
        } } });
        assert_eq!(
            tool_error(&result),
            "not_found: item not found: 9\n{\"id\":9}"
        );
        let result = json!({ "structuredContent": { "error": {
            "code": "unauthorized", "message": "Unauthorized: unknown", "details": { "reason": "unknown" }
        } } });
        let text = tool_error(&result);
        assert!(
            text.starts_with(
                "unauthorized: Unauthorized: unknown\n{\"reason\":\"unknown\"}\nMake a new token"
            ),
            "{text}"
        );
        let result = json!({ "structuredContent": { "error": {
            "code": "conflict", "message": "Conflict"
        } } });
        assert_eq!(tool_error(&result), "conflict: Conflict");
    }

    #[test]
    fn the_text_of_an_error_of_the_session() {
        assert_eq!(
            session_error(&SessionError::Unreachable, "http://h/mcp"),
            "nazarick daemon is not reachable at http://h/mcp\nStart it with: nazarick-ctl serve"
        );
        assert_eq!(
            session_error(&SessionError::Protocol("x: y".to_string()), "http://h/mcp"),
            "x: y"
        );
    }

    #[test]
    fn the_4_options_go_back_on_the_command_line_of_the_second_step() {
        let none = flags(None, None);
        assert_eq!(none.argv().len(), 2);
        assert_eq!(none.argv()[0], "--url");
        let all = CliFlags {
            token_file: Some("data/cli.token".into()),
            compact: true,
            ..flags(None, Some("x"))
        };
        let argv: Vec<String> = all
            .argv()
            .iter()
            .map(|word| word.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            argv,
            [
                "--url",
                "http://127.0.0.1:1/mcp",
                "--token-file",
                "data/cli.token",
                "--compact"
            ]
        );
    }

    /// The flags after [`hoist`] on the words, and the words that stay.
    fn hoisted(line: &[&str], before: CliFlags) -> (CliFlags, Vec<String>) {
        let mut flags = before;
        let mut line = words(line);
        hoist(&mut line, &mut flags)
            .ok()
            .expect("the 4 options are correct");
        (flags, line)
    }

    #[test]
    fn the_4_options_after_the_tool_go_to_the_flags() {
        // The words of the tool keep their order, and each option leaves the words.
        let (after, kept) = hoisted(
            &[
                "search",
                "--query",
                "x",
                "--compact",
                "--kinds",
                "task",
                "--token",
                "t2",
            ],
            flags(Some("t"), None),
        );
        assert_eq!(kept, words(&["search", "--query", "x", "--kinds", "task"]));
        assert_eq!(after.token.as_deref(), Some("t2"));
        assert!(after.compact);

        // The form with `=`, and the file of the token.
        let (after, kept) = hoisted(
            &[
                "whoami",
                "--url=http://h:2/mcp",
                "--token-file=data/cli.token",
            ],
            flags(None, None),
        );
        assert_eq!(kept, words(&["whoami"]));
        assert_eq!(after.url, "http://h:2/mcp");
        assert_eq!(
            after.token_file.as_deref(),
            Some(std::path::Path::new("data/cli.token"))
        );
        assert!(!after.compact);

        // No option: the flags and the words are the same.
        let (after, kept) = hoisted(&["search", "--history", "--note", "@-"], flags(None, None));
        assert_eq!(kept, words(&["search", "--history", "--note", "@-"]));
        assert_eq!(after.url, "http://127.0.0.1:1/mcp");
        assert!(after.token.is_none() && after.token_file.is_none() && !after.compact);
    }

    #[test]
    fn an_option_after_the_tool_that_comes_again_replaces_its_value() {
        let (after, _) = hoisted(
            &["search", "--token", "t2", "--compact", "--compact"],
            flags(Some("t"), None),
        );
        assert_eq!(after.token.as_deref(), Some("t2"));
        assert!(after.token_file.is_none());
        assert!(after.compact);
    }

    #[test]
    fn an_option_after_the_tool_with_no_value_is_an_error() {
        for (word, name) in [("--url", "--url"), ("--token", "--token")] {
            let mut line = words(&["search", word]);
            let error = hoist(&mut line, &mut flags(None, None)).unwrap_err();
            let Error::Message(text) = error else {
                panic!("the error is a message");
            };
            assert_eq!(
                text,
                format!("the argument '{name}' needs a value"),
                "{word}"
            );
        }
        // `--compact` needs no value, and the next word stays in the words.
        let (_, kept) = hoisted(&["search", "--compact", "x"], flags(None, None));
        assert_eq!(kept, words(&["search", "x"]));
    }

    #[test]
    fn the_2_sources_of_the_token_after_the_tool_are_an_error() {
        let error = hoist(
            &mut words(&["search", "--token-file", "p"]),
            &mut flags(Some("t"), None),
        )
        .unwrap_err();
        let Error::Message(text) = error else {
            panic!("the error is a message");
        };
        assert_eq!(
            text,
            "the argument '--token <TOKEN>' cannot be used with '--token-file <PATH>'"
        );
    }

    #[test]
    fn the_advice_goes_to_an_unknown_argument_of_a_tool_only() {
        let tools = [json!({ "name": "search" })];
        let unknown = || {
            clap::Error::raw(
                clap::error::ErrorKind::UnknownArgument,
                "unexpected argument 'x' found\n\nUsage: ...\n",
            )
        };
        // The name of a tool: the advice is in the message.
        let error = parse_error(unknown(), &words(&["search", "x"]), &tools);
        let Error::Message(text) = error else {
            panic!("the error is a message");
        };
        assert_eq!(
            text,
            "unexpected argument 'x' found\n\
             the tool `search` takes no value without an option. Its arguments: nazarick cli \
             help search"
        );
        // A word that is not a name of a tool, the subcommand `help`, and each other error
        // of clap keep their message.
        for kept in [
            words(&["--no-such-option", "search"]),
            words(&["nope", "--x"]),
            words(&["help", "search", "--x"]),
        ] {
            assert!(
                matches!(parse_error(unknown(), &kept, &tools), Error::Clap(_)),
                "{kept:?}"
            );
        }
        let missing = clap::Error::raw(
            clap::error::ErrorKind::MissingRequiredArgument,
            "error: a necessary argument is absent\n",
        );
        assert!(matches!(
            parse_error(missing, &words(&["search"]), &tools),
            Error::Clap(_)
        ));
    }
}
