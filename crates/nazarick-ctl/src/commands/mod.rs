//! The commands: each function calls the API, then prints the answer.

mod ask;
mod describe;
pub mod edit;
mod gates;
mod history;
mod identity;
mod items;
pub mod recovery;
pub mod reload;
mod restart;
mod search;
pub mod skill;
mod transfer;

use std::io::Write;

use nazarick_app::api::Api;
use nazarick_core::error::{Error, Result};

use crate::cli::{Commands, IdentityCommand};
use crate::output::{print_json, print_text};

/// Runs one command and prints its answer on `out`: the JSON form with `json`, or the text
/// form. The result is `true` when the command asks for the exit code 1 although its report
/// is printed: an import with at least one file that failed.
///
/// `serve` does not use the API: `main` runs it before it opens the API.
pub fn run(command: Commands, api: &dyn Api, json: bool, out: &mut dyn Write) -> Result<bool> {
    match command {
        Commands::Describe => describe::describe(api, out, json).map(|_| false),
        Commands::Import {
            source,
            dry_run,
            replace,
        } => transfer::import(
            api,
            out,
            json,
            transfer::ImportArgs {
                source,
                dry_run,
                replace,
            },
        )
        .map(|report| report.has_failures()),
        Commands::Export {
            profile,
            include_phantom,
            prune,
            dry_run,
        } => transfer::export(
            api,
            out,
            json,
            transfer::ExportArgs {
                profile,
                include_phantom,
                prune,
                dry_run,
            },
        )
        .map(|_| false),
        other => run_other(other, api, json, out).map(|_| false),
    }
}

/// Runs a command whose success alone decides the exit code.
fn run_other(command: Commands, api: &dyn Api, json: bool, out: &mut dyn Write) -> Result<()> {
    match command {
        // `run` and `main` handle these commands before they call this function.
        Commands::Describe
        | Commands::Skill { .. }
        | Commands::Reload
        | Commands::Import { .. }
        | Commands::Export { .. }
        | Commands::Edit { .. }
        | Commands::New { .. } => Err(Error::internal("This command does not use `run_other`.")),
        Commands::Serve { .. } => Err(Error::internal(
            "The command `serve` does not use the API: it runs before the API opens.",
        )),
        Commands::Restart => restart::restart(api, out, json),
        Commands::Status => restart::status(api, out, json),
        Commands::Identity { command } => match command {
            IdentityCommand::Issue {
                name,
                workspace,
                branch,
                project,
                gate,
            } => identity::issue(
                api,
                out,
                json,
                nazarick_app::dto::IdentityRequest {
                    name,
                    workspace,
                    branch,
                    project,
                    gate,
                },
            ),
            IdentityCommand::Release { target } => identity::release(
                api,
                out,
                json,
                nazarick_app::dto::IdentityReleaseRequest { target },
            ),
            IdentityCommand::Whoami { token } => identity::whoami(api, out, json, token.as_deref()),
        },
        Commands::Gates { state, branch } => gates::gates(api, out, json, state, branch),
        Commands::Release { gates } => gates::release(api, out, json, gates),
        Commands::Discard { gates, apply } => gates::discard(api, out, json, gates, apply),
        Commands::RenameGate { from, to } => gates::rename(api, out, json, from, to),
        Commands::Search {
            query,
            kinds,
            project,
            status,
            tag,
            mentions,
            related_to,
            related_type,
            updated_after,
            updated_before,
            limit,
        } => search::search(
            api,
            out,
            json,
            search::SearchArgs {
                query,
                kinds,
                project,
                status,
                tag,
                mentions,
                related_to,
                related_type,
                updated_after,
                updated_before,
                limit,
            },
        ),
        Commands::Ask {
            question,
            kinds,
            project,
            limit,
        } => ask::ask(
            api,
            out,
            json,
            ask::AskArgs {
                question,
                kinds,
                project,
                limit,
            },
        ),
        Commands::List {
            kind,
            project,
            status,
            tag,
            related_to,
            min_tokens,
            limit,
            sort,
        } => items::list(
            api, out, json, kind, project, status, tag, related_to, min_tokens, limit, sort,
        ),
        Commands::Show {
            item,
            format,
            history,
            project,
        } => items::show(api, out, json, item, project, format, history),
        Commands::Graph {
            item,
            depth,
            project,
        } => items::graph(api, out, json, item, project, depth),
        Commands::History {
            item,
            identity,
            since,
            limit,
        } => history::history(api, out, json, item, identity, since, limit),
        Commands::Restore {
            to, item, apply, ..
        } => recovery::restore(
            api,
            out,
            json,
            recovery::RestoreArgs {
                to: to.unwrap_or_default(),
                item,
                apply,
            },
        ),
        Commands::Undo {
            identity,
            since,
            apply,
        } => recovery::undo(api, out, json, identity, since, apply),
        Commands::Snapshot => recovery::snapshot(api, out, json),
        Commands::Snapshots => recovery::snapshots(api, out, json),
        Commands::Purge { apply } => recovery::purge(api, out, json, apply),
    }
}

/// Prints the answer: the JSON form with `json`, or the text form.
///
/// `text` makes the text form from the answer; it is a pure function, so a unit test can check
/// it.
pub(super) fn print_answer<T, F>(answer: &T, text: F, json: bool, out: &mut dyn Write) -> Result<()>
where
    T: serde::Serialize,
    F: FnOnce(&T) -> String,
{
    if json {
        print_json(answer, out)
    } else {
        print_text(&text(answer), out)
    }
}
