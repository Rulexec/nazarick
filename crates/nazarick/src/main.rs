//! The binary `nazarick`: the bridge of MCP (`nazarick mcp`, FR-56), the tools of MCP on
//! a command line (`nazarick cli`), the skill page (`nazarick skill`), and the page of a
//! skill of the base (`nazarick load-skill`).
//!
//! This binary is for the agents. It has the 4 subcommands only: it has no command of the
//! CLI, it reads no config file and no environment variable, and it has no admin token. No
//! admin operation is a tool of MCP, thus `cli` cannot reach one. The other binary,
//! `nazarick-ctl`, is for the human.

mod bridge;
mod cli;
mod load_skill;
mod skill;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};

/// The binary `nazarick`.
#[derive(Parser)]
#[command(
    name = "nazarick",
    version,
    about = "Nazarick for the agents: the skill page, the page of a skill, the bridge of MCP, and the tools of MCP on a command line",
    subcommand_required = true
)]
struct Cli {
    /// The command to run: `skill`, `load-skill`, `mcp` or `cli`.
    #[command(subcommand)]
    command: Command,
}

/// A command of the binary.
#[derive(Subcommand)]
enum Command {
    /// Print the skill page of Nazarick: the tools, the gates and the command line. Needs no daemon and no token.
    Skill,
    /// Print the page of a skill item as Markdown, with no marker line. Needs the daemon and no token.
    LoadSkill(LoadSkillOptions),
    /// Run the bridge: the messages of the standard input go to the daemon.
    Mcp {
        /// The URL of the MCP endpoint of the daemon.
        #[arg(long, value_name = "URL", default_value = bridge::DEFAULT_URL)]
        url: String,
    },
    /// Run the tools of MCP from a command line
    Cli(CliOptions),
}

/// The arguments of `nazarick load-skill`.
#[derive(Args)]
pub(crate) struct LoadSkillOptions {
    /// The slug of the item of the kind `skill`.
    #[arg(value_name = "SLUG")]
    pub(crate) slug: String,
    /// The URL of the MCP endpoint of the daemon.
    #[arg(long, value_name = "URL", default_value = bridge::DEFAULT_URL)]
    pub(crate) url: String,
    /// The token of the identity. With no token, the read has the view of the human.
    #[arg(long, value_name = "TOKEN", conflicts_with = "token_file")]
    pub(crate) token: Option<String>,
    /// The file of the token of the identity.
    #[arg(long, value_name = "PATH")]
    pub(crate) token_file: Option<PathBuf>,
    /// The name of the project of the skill.
    #[arg(long, value_name = "NAME")]
    pub(crate) project: Option<String>,
}

/// The arguments of `nazarick cli`: the 4 options, then the tool and its arguments.
///
/// The command line has 2 steps. First clap reads the 4 options, and it keeps the other
/// words. The 4 options are correct at any position: `cli` moves the ones after the tool to
/// the flags ([`cli::hoist`]). Then `cli` reads the schemas of the tools from the daemon, and
/// it builds the command of clap with one subcommand per tool ([`cli::tools`]). Thus the help
/// of a tool has the form of the help of clap. The help flag is off here, because `--help`
/// goes to the second step: the help of `cli` has the list of the tools.
#[derive(Args)]
#[command(disable_help_flag = true)]
struct CliOptions {
    #[command(flatten)]
    flags: CliFlags,
    /// The tool and its arguments, or `help <tool>`. Each word goes to the second step. The
    /// 4 options after the tool are in the words too: `cli` reads them again.
    #[arg(
        trailing_var_arg = true,
        allow_hyphen_values = true,
        value_name = "TOOL"
    )]
    words: Vec<OsString>,
}

/// The 4 options of `nazarick cli`. `cli` uses the same definition for its command of the
/// second step: there is one list of the options.
#[derive(Args, Clone)]
pub(crate) struct CliFlags {
    /// The URL of the MCP endpoint of the daemon.
    #[arg(long, value_name = "URL", default_value = bridge::DEFAULT_URL)]
    pub(crate) url: String,
    /// The token of the identity. `identity` gives it.
    #[arg(long, value_name = "TOKEN", conflicts_with = "token_file")]
    pub(crate) token: Option<String>,
    /// The file of the token of the identity. Each tool reads it. `identity` writes it.
    #[arg(long, value_name = "PATH")]
    pub(crate) token_file: Option<PathBuf>,
    /// Print the answer as JSON on one line.
    #[arg(long)]
    pub(crate) compact: bool,
}

impl CliFlags {
    /// The 4 options as they were on the command line, for the command of the second step.
    pub(crate) fn argv(&self) -> Vec<OsString> {
        let mut argv = vec![OsString::from("--url"), OsString::from(&self.url)];
        if let Some(token) = &self.token {
            argv.extend([OsString::from("--token"), OsString::from(token)]);
        }
        if let Some(path) = &self.token_file {
            argv.extend([OsString::from("--token-file"), OsString::from(path)]);
        }
        if self.compact {
            argv.push(OsString::from("--compact"));
        }
        argv
    }
}

fn main() -> ExitCode {
    // `--help` and `--version` print their text on stdout and give the exit code 0: clap does
    // it before the bridge reads its input.
    //
    // A usage error (an unknown command or argument, a missing command) has the form of the
    // errors of `nazarick-ctl`: `error: <message>` on stderr and the exit code 1. The two
    // binaries share no crate, thus each one has its copy of `usage_message`.
    let parsed = Cli::try_parse();
    // With no command, the message of clap is the help text of the binary.
    if let Err(error) = &parsed
        && let Some(message) = missing_command_message(error)
    {
        eprintln!("error: {message}");
        return ExitCode::FAILURE;
    }
    let cli = match parsed {
        Ok(cli) => cli,
        Err(error) if !error.use_stderr() => error.exit(),
        Err(error) => {
            eprintln!("error: {}", usage_message(&error.to_string()));
            return ExitCode::FAILURE;
        }
    };
    match cli.command {
        Command::Skill => skill::run(),
        Command::LoadSkill(options) => load_skill::run(options),
        Command::Mcp { url } => run_bridge(&url),
        Command::Cli(options) => cli::run(cli::Options {
            flags: options.flags,
            words: options.words,
        }),
    }
}

/// Runs the bridge: the messages of the standard input go to the daemon at `url`. The errors
/// of the bridge are on stderr; the exit code is 0 at the end of the standard input.
fn run_bridge(url: &str) -> ExitCode {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    bridge::run(
        url,
        &mut stdin.lock(),
        &mut stdout.lock(),
        &mut std::io::stderr(),
    );
    ExitCode::SUCCESS
}

/// The message for a command line with no command. The result is `None` for each other
/// error of clap.
///
/// With no command, the message of clap is not usable: with no argument, it is the help
/// text of the binary (no line `error:`); with an argument, it is longer than necessary. The
/// 2 kinds of clap give one short message. The message names `skill` first: the skill page
/// says how to use Nazarick.
fn missing_command_message(error: &clap::Error) -> Option<&'static str> {
    matches!(
        error.kind(),
        clap::error::ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
            | clap::error::ErrorKind::MissingSubcommand
    )
    .then_some("a command is necessary. Try: nazarick skill, nazarick load-skill <slug> --help, or nazarick mcp --help")
}

/// The message of a usage error of clap: the text before the first blank line, without the
/// prefix `error: `. The text after the first blank line is the usage and the advice to try
/// `--help`.
pub(crate) fn usage_message(text: &str) -> String {
    let head = text
        .lines()
        .take_while(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    head.strip_prefix("error: ").unwrap_or(&head).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The error of clap for a command line that it refuses. A command line that clap accepts
    /// makes the test fail.
    fn refused(arguments: &[&str]) -> clap::Error {
        let command_line = std::iter::once("nazarick").chain(arguments.iter().copied());
        Cli::try_parse_from(command_line)
            .err()
            .expect("clap accepts the command line")
    }

    #[test]
    fn usage_message_keeps_the_text_before_the_first_blank_line() {
        assert_eq!(
            usage_message("error: bad value\n\nFor more information, try '--help'.\n"),
            "bad value"
        );
        assert_eq!(usage_message("error: bad value\n"), "bad value");
    }

    #[test]
    fn mcp_reads_the_url_and_its_default() {
        match Cli::try_parse_from(["nazarick", "mcp", "--url", "http://127.0.0.1:9/mcp"]) {
            Ok(cli) => {
                let Command::Mcp { url } = cli.command else {
                    panic!("the command is not `mcp`");
                };
                assert_eq!(url, "http://127.0.0.1:9/mcp");
            }
            Err(error) => panic!("clap refuses the command line: {error}"),
        }
        let cli = Cli::try_parse_from(["nazarick", "mcp"]).expect("`mcp` alone is accepted");
        let Command::Mcp { url } = cli.command else {
            panic!("the command is not `mcp`");
        };
        assert_eq!(url, bridge::DEFAULT_URL);
    }

    #[test]
    fn cli_reads_its_options_and_the_words_of_the_tool() {
        let cli = Cli::try_parse_from([
            "nazarick",
            "cli",
            "--url",
            "http://127.0.0.1:9/mcp",
            "--token-file",
            "data/cli.token",
            "--compact",
            "search",
            "--query",
            "a text",
            "--kinds",
            "task,plan",
            "--limit",
        ])
        .expect("clap accepts the command line of `cli`");
        let Command::Cli(options) = cli.command else {
            panic!("the command is not `cli`");
        };
        let flags = &options.flags;
        assert_eq!(flags.url, "http://127.0.0.1:9/mcp");
        assert_eq!(flags.token, None);
        assert_eq!(
            flags.token_file.as_deref(),
            Some(std::path::Path::new("data/cli.token"))
        );
        assert!(flags.compact);
        let words: Vec<&str> = options
            .words
            .iter()
            .map(|word| word.to_str().expect("UTF-8"))
            .collect();
        // Each word after the name of the tool goes to the tool, with the hyphens.
        assert_eq!(
            words,
            [
                "search",
                "--query",
                "a text",
                "--kinds",
                "task,plan",
                "--limit"
            ]
        );
    }

    #[test]
    fn cli_with_no_tool_is_accepted_and_the_2_sources_of_the_token_conflict() {
        let cli = Cli::try_parse_from(["nazarick", "cli"]).expect("`cli` alone is accepted");
        let Command::Cli(options) = cli.command else {
            panic!("the command is not `cli`");
        };
        assert_eq!(options.flags.url, bridge::DEFAULT_URL);
        assert!(options.words.is_empty());

        let error = refused(&["cli", "--token", "t", "--token-file", "p"]);
        assert!(error.use_stderr());
        assert!(
            usage_message(&error.to_string()).contains("cannot be used with"),
            "{error}"
        );
    }

    #[test]
    fn the_other_commands_are_usage_errors() {
        // `serve`, `list`, `purge` and `identity` are commands of `nazarick-ctl`. (A command
        // line with no command has its own test, and `skill` is a command of this binary.)
        for line in [
            vec!["serve"],
            vec!["reload"],
            vec!["list", "--kind", "task"],
            vec!["purge", "--apply"],
            vec!["identity", "issue"],
            vec!["import"],
            vec!["snapshot"],
        ] {
            let error = refused(&line);
            assert!(error.use_stderr(), "{line:?} is not refused");
            let message = usage_message(&error.to_string());
            assert!(
                message.starts_with("unrecognized subcommand"),
                "{line:?}: {message}"
            );
        }
    }

    #[test]
    fn skill_is_a_command_with_no_option() {
        let cli = Cli::try_parse_from(["nazarick", "skill"]).expect("`skill` is accepted");
        assert!(matches!(cli.command, Command::Skill));
        for line in [
            vec!["skill", "--write"],
            vec!["skill", "--out", "page.md"],
            vec!["skill", "extra"],
        ] {
            let error = refused(&line);
            assert!(error.use_stderr(), "{line:?} is not refused");
        }
        assert!(!refused(&["skill", "--help"]).use_stderr());
    }

    #[test]
    fn load_skill_reads_the_slug_and_its_options() {
        let cli = Cli::try_parse_from([
            "nazarick",
            "load-skill",
            "--url",
            "http://127.0.0.1:9/mcp",
            "--token",
            "t",
            "--project",
            "p",
            "mitts",
        ])
        .expect("`load-skill` is accepted");
        let Command::LoadSkill(options) = cli.command else {
            panic!("the command is not `load-skill`");
        };
        assert_eq!(options.slug, "mitts");
        assert_eq!(options.url, "http://127.0.0.1:9/mcp");
        assert_eq!(options.token.as_deref(), Some("t"));
        assert_eq!(options.token_file.as_deref(), None);
        assert_eq!(options.project.as_deref(), Some("p"));

        // The slug only: the default URL, and no token and no project.
        let cli = Cli::try_parse_from(["nazarick", "load-skill", "mitts"])
            .expect("`load-skill` with a slug is accepted");
        let Command::LoadSkill(options) = cli.command else {
            panic!("the command is not `load-skill`");
        };
        assert_eq!(options.url, bridge::DEFAULT_URL);
        assert!(options.token.is_none());
        assert!(options.token_file.is_none());
        assert!(options.project.is_none());
    }

    #[test]
    fn load_skill_has_no_other_option() {
        for line in [
            vec!["load-skill"],
            vec!["load-skill", "--compact", "mitts"],
            vec!["load-skill", "mitts", "--write"],
            vec!["load-skill", "mitts", "mitts-2"],
            vec!["load-skill", "--token", "t", "--token-file", "p", "mitts"],
            vec!["load-skill", "--project"],
        ] {
            let error = refused(&line);
            assert!(error.use_stderr(), "{line:?} is not refused");
        }
        assert!(!refused(&["load-skill", "--help"]).use_stderr());
        // A file of the token alone is correct: the conflict is with `--token` only.
        let command_line = ["nazarick", "load-skill", "--token-file", "p", "mitts"];
        Cli::try_parse_from(command_line).expect("`--token-file` alone is accepted");
    }

    #[test]
    fn help_and_version_do_not_use_stderr() {
        assert!(!refused(&["--help"]).use_stderr());
        assert!(!refused(&["--version"]).use_stderr());
        assert!(!refused(&["mcp", "--help"]).use_stderr());
    }

    #[test]
    fn a_command_line_with_no_command_has_its_own_message() {
        assert_eq!(
            missing_command_message(&refused(&[])),
            Some(
                "a command is necessary. Try: nazarick skill, nazarick load-skill <slug> --help, or nazarick mcp --help"
            )
        );
        assert_eq!(missing_command_message(&refused(&["serve"])), None);
    }
}
