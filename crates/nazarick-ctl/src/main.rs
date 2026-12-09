//! The binary `nazarick-ctl`: the command line interface for the human. It has `serve` and
//! each command of the CLI. The other binary, `nazarick`, is the bridge of MCP for the agents.

mod cli;
mod client;
mod commands;
mod output;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use clap::Parser;
use nazarick_app::clock::SystemClock;
use nazarick_core::config::Config;
use nazarick_core::error::{Error, ErrorCode, Result};
use nazarick_server::daemon::DaemonError;
use serde_json::json;

use crate::cli::{Cli, Commands};
use crate::commands::skill;

/// The path of the config file, relative to the home directory of the user.
const DEFAULT_CONFIG_PATH: &str = ".config/nazarick/config.yaml";

fn main() -> ExitCode {
    // `--help` and `--version` print their text on stdout and give the exit code 0: clap does
    // it before the binary reads any file.
    //
    // A usage error of clap (an unknown command or argument, a bad number, a missing argument)
    // has the form of the other errors: `error: <message>` on stderr and the exit code 1, or
    // the JSON form when an argument of the process is `--json`. The message of clap ends with
    // the usage and the advice to try `--help`; the error keeps the message only.
    let parsed = Cli::try_parse();
    // With no command, the message of clap is the help text of the binary.
    if let Err(error) = &parsed
        && let Some(message) = missing_command_message(error)
    {
        let error = Error::invalid("arguments", message);
        output::print_error(&error, json_argument());
        return ExitCode::FAILURE;
    }
    let cli = match parsed {
        Ok(cli) => cli,
        Err(error) if !error.use_stderr() => error.exit(),
        Err(error) => {
            let error = Error::invalid("arguments", usage_message(&error.to_string()));
            output::print_error(&error, json_argument());
            return ExitCode::FAILURE;
        }
    };
    let json = cli.json;
    match run(cli) {
        // The exit code is 1 when an import has a file that failed: its report is printed.
        Ok(failed) if failed => ExitCode::FAILURE,
        Ok(_) => ExitCode::SUCCESS,
        // The reader of stdout closed it: it got what it wanted.
        Err(error) if output::is_broken_pipe(&error) => ExitCode::SUCCESS,
        Err(error) => {
            output::print_error(&error, json);
            ExitCode::FAILURE
        }
    }
}

/// Runs the command of the command line.
fn run(cli: Cli) -> Result<bool> {
    let Cli {
        config: config_path,
        json,
        command,
    } = cli;
    if let Commands::Serve { handover } = &command {
        serve(config_path.as_deref(), handover.as_deref())?;
        return Ok(false);
    }
    // `skill` needs no daemon and no config file: it runs before the load of the config.
    if let Commands::Skill { write, out } = &command {
        let stdout = std::io::stdout();
        return skill::skill(
            &mut stdout.lock(),
            skill::SkillArgs {
                write: *write,
                out: out.clone(),
            },
        )
        .map(|_| false);
    }
    let config = load_config(config_path.as_deref())?;
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    // `restore --snapshot` is the only command that opens the database file directly: the
    // daemon must be stopped, so the command makes no client of the daemon.
    if let Commands::Restore {
        snapshot: Some(path),
        ..
    } = &command
    {
        return commands::recovery::restore_snapshot(&config, path, json, &mut out).map(|_| false);
    }
    // `reload` reads the config file to find the daemon: when `server.port` or `data_dir`
    // changed in the file, the error says why the daemon is not there.
    let api = match client::open_api(&config) {
        Ok(api) => api,
        Err(error) if matches!(command, Commands::Reload) => {
            return Err(commands::reload::unavailable_with_advice(error));
        }
        Err(error) => return Err(error),
    };
    if let Commands::Reload = command {
        return commands::reload::reload(&api, &mut out, json).map(|_| false);
    }
    // `edit` and `new` write a file in the data directory and run an editor.
    if let Commands::Edit {
        item,
        editor,
        from,
        project,
    } = &command
    {
        return commands::edit::edit(
            &api,
            &config,
            &mut out,
            json,
            commands::edit::EditArgs {
                item: item.clone(),
                project: project.clone(),
                editor: editor.clone(),
                from: from.clone(),
            },
        )
        .map(|_| false);
    }
    if let Commands::New { kind, editor } = &command {
        return commands::edit::new(
            &api,
            &config,
            &mut out,
            json,
            commands::edit::NewArgs {
                kind: kind.clone(),
                editor: editor.clone(),
            },
        )
        .map(|_| false);
    }
    commands::run(command, &api, json, &mut out)
}

/// Runs the daemon until a signal stops it. The daemon keeps the path of the config file: the
/// command `reload` makes it read the file again.
///
/// `handover` is the value of the hidden option `--handover`: the process is then the new
/// process of a restart, and the daemon takes over the 2 listeners of the old process. Without
/// the option, the daemon binds its 2 ports. The old daemon gives the new process the path of
/// the config file, thus the new daemon can reload its config too.
fn serve(config_path: Option<&Path>, handover: Option<&str>) -> Result<()> {
    let path = config_file_path(config_path).inspect_err(|error| start_failure(handover, error))?;
    let config = Config::load(&path).inspect_err(|error| start_failure(handover, error))?;
    let log_level = nazarick_server::daemon::init_logging(&config)
        .map_err(Error::internal)
        .inspect_err(|error| start_failure(handover, error))?;
    let runtime = tokio::runtime::Runtime::new().map_err(Error::internal)?;
    let clock = Arc::new(SystemClock);
    runtime
        .block_on(async {
            match handover {
                Some(option) => {
                    nazarick_server::daemon::run_taken_over(
                        config,
                        clock,
                        Some(path),
                        log_level,
                        option,
                    )
                    .await
                }
                None => {
                    nazarick_server::daemon::run_daemon_with_path(
                        Some(path),
                        config,
                        clock,
                        log_level,
                        nazarick_server::daemon::shutdown_signals(),
                    )
                    .await
                }
            }
        })
        .map_err(|error| match error {
            DaemonError::AlreadyRunning(port) => Error::new(
                ErrorCode::Conflict,
                DaemonError::AlreadyRunning(port).to_string(),
                json!({ "port": port }),
            ),
            DaemonError::Start(error) => error,
            DaemonError::Restart(text) => Error::internal(text),
        })
}

/// Tells the old daemon that its new process cannot start, when the process is the new
/// process of a restart. The old daemon keeps its listeners and continues to serve.
fn start_failure(handover: Option<&str>, error: &Error) {
    if let Some(option) = handover {
        nazarick_server::daemon::report_start_failure(option, &error.message);
    }
}

/// Loads the config from `path`, or from `$HOME/.config/nazarick/config.yaml`.
///
/// The error of a bad file, or of a missing file, is the error of `Config::load`: its message
/// has the file and the key.
fn load_config(path: Option<&Path>) -> Result<Config> {
    Config::load(&config_file_path(path)?)
}

/// The path of the config file: `path`, or `$HOME/.config/nazarick/config.yaml`. The path is
/// absolute after [`Config::load`], which makes a relative path absolute.
fn config_file_path(path: Option<&Path>) -> Result<PathBuf> {
    match path {
        Some(path) => Ok(path.to_path_buf()),
        None => default_config_path(),
    }
}

/// The path of the config file in the home directory of the user.
fn default_config_path() -> Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .ok_or_else(|| {
            Error::invalid(
                "config",
                "the path of the config file is not known: give --config",
            )
        })?;
    Ok(PathBuf::from(home).join(DEFAULT_CONFIG_PATH))
}

/// `true` when an argument of the process is exactly `--json`.
///
/// The command line was refused, thus the value of `--json` comes from the arguments of the
/// process and not from the parse.
fn json_argument() -> bool {
    std::env::args_os()
        .skip(1)
        .any(|argument| argument == "--json")
}

/// The message for a command line with no command. The result is `None` for each other
/// error of clap.
///
/// With no command, the message of clap is not usable: with no argument, it is the help
/// text of the binary (no line `error:`); with an argument, it has the list of the 23
/// commands. The 2 kinds of clap give one short message.
fn missing_command_message(error: &clap::Error) -> Option<&'static str> {
    matches!(
        error.kind(),
        clap::error::ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
            | clap::error::ErrorKind::MissingSubcommand
    )
    .then_some("a command is necessary. Try: nazarick-ctl --help")
}

/// The message of a usage error of clap: the text before the first blank line, without the
/// prefix `error: `. The text after the first blank line is the usage and the advice to try
/// `--help`.
fn usage_message(text: &str) -> String {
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
        let command_line = std::iter::once("nazarick-ctl").chain(arguments.iter().copied());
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
    }

    #[test]
    fn usage_message_keeps_the_lines_of_a_message_that_has_many() {
        assert_eq!(
            usage_message(
                "error: the following required arguments were not provided:\n  --kind <KIND>\n\n\
                 Usage: nazarick-ctl list --kind <KIND>\n\nFor more information, try '--help'.\n"
            ),
            "the following required arguments were not provided:\n  --kind <KIND>"
        );
    }

    #[test]
    fn usage_message_gives_the_message_without_the_prefix() {
        assert_eq!(usage_message("error: bad value\n"), "bad value");
    }

    #[test]
    fn the_message_of_a_usage_error_of_clap_has_no_prefix_no_usage_and_no_style() {
        let error = refused(&["list", "--bogus"]);
        assert!(error.use_stderr());
        let message = usage_message(&error.to_string());
        assert_eq!(message, "unexpected argument '--bogus' found");
    }

    #[test]
    fn the_message_of_a_bad_number_has_no_prefix() {
        let error = refused(&["list", "--kind", "task", "--limit", "x"]);
        let message = usage_message(&error.to_string());
        assert_eq!(
            message,
            "invalid value 'x' for '--limit <LIMIT>': invalid digit found in string"
        );
    }

    #[test]
    fn help_and_version_do_not_use_stderr() {
        assert!(!refused(&["--help"]).use_stderr());
        assert!(!refused(&["--version"]).use_stderr());
    }

    #[test]
    fn a_command_line_with_no_command_has_its_own_message() {
        assert_eq!(
            missing_command_message(&refused(&[])),
            Some("a command is necessary. Try: nazarick-ctl --help")
        );
        assert_eq!(
            missing_command_message(&refused(&["--json"])),
            missing_command_message(&refused(&[]))
        );
        assert_eq!(missing_command_message(&refused(&["list"])), None);
    }
}
