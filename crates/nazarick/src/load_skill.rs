//! The command `load-skill`: prints the page of an item of the kind `skill` on stdout.
//!
//! The page comes from the tool `load_skill` of the daemon: it is the Markdown of the page,
//! with no marker line, and without the blocks that are phantom for the caller. Only the page
//! goes on stdout: an agent reads the text as the instructions of a skill.
//!
//! The command needs the daemon, and no token. With no token, the read has the view of the
//! human. The options are `--url`, `--token` and `--token-file`, with the same meaning as for
//! `nazarick cli`, and `--project` for the project of the skill. The command reads no
//! environment variable.
//!
//! The command makes one session of MCP, as `cli` does, and sends one request `tools/call`:
//! its command line is fixed, thus it needs no `tools/list`.
//!
//! A closed pipe (`nazarick load-skill <slug> | head`) is not a failure: the reader got what
//! it wanted, and the exit code is 0.

use std::process::ExitCode;

use serde_json::json;

use crate::LoadSkillOptions;
use crate::cli::{self, Error, session::Session};

/// The name of the tool of MCP that reads the page of a skill.
const TOOL: &str = "load_skill";

/// Runs the command `load-skill`.
///
/// The page goes on stdout, as it is, and the exit code is 0. An error gives `error:
/// <message>` on stderr and the exit code 1.
pub(crate) fn run(options: LoadSkillOptions) -> ExitCode {
    match execute(&options) {
        Ok(()) => ExitCode::SUCCESS,
        // The reader of stdout closed it: it got what it wanted.
        Err(Error::ClosedPipe) => ExitCode::SUCCESS,
        Err(Error::Message(message)) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
        // `execute` gives the 2 kinds of error only.
        Err(Error::Clap(_) | Error::HelpWithoutDaemon(_)) => ExitCode::FAILURE,
    }
}

/// Reads the page of the skill and prints it.
fn execute(options: &LoadSkillOptions) -> Result<(), Error> {
    // The token is read before the session: a file with no token sends no request.
    let token = cli::read_token(options.token.as_deref(), options.token_file.as_deref())
        .map_err(Error::Message)?;
    let mut arguments = json!({ "skill": options.slug });
    if let Some(project) = &options.project {
        arguments["project"] = json!(project);
    }
    if let Some(token) = &token {
        arguments["token"] = json!(token);
    }
    let url = &options.url;
    let mut session =
        Session::open(url).map_err(|error| Error::Message(cli::session_error(&error, url)))?;
    let result = session
        .request(
            "tools/call",
            json!({ "name": TOOL, "arguments": arguments }),
        )
        .map_err(|error| Error::Message(cli::session_error(&error, url)))?;
    if result["isError"].as_bool() == Some(true) {
        return Err(Error::Message(cli::tool_error(&result)));
    }
    let page = result["structuredContent"]["markdown"]
        .as_str()
        .ok_or_else(|| Error::Message(format!("the answer of {TOOL} has no markdown")))?;
    cli::write_answer(&mut std::io::stdout().lock(), page)
}
