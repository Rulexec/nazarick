//! The definitions of the command line: the global arguments and the commands.

use std::path::PathBuf;

use clap::{Parser, Subcommand};

/// A shared, branch-aware knowledge base for AI agents.
///
/// The binary `nazarick-ctl` is for the human: `serve` and each command of the CLI. The other
/// binary, `nazarick`, is the bridge of MCP for the agents.
#[derive(Parser)]
#[command(
    name = "nazarick-ctl",
    version,
    about = "A shared, branch-aware knowledge base for AI agents"
)]
pub struct Cli {
    /// The path of the config file. The environment variable NAZARICK_CONFIG gives it too.
    #[arg(long, global = true, value_name = "PATH", env = "NAZARICK_CONFIG")]
    pub config: Option<PathBuf>,
    /// Print the JSON answer on stdout.
    #[arg(long, global = true)]
    pub json: bool,
    /// The command to run.
    #[command(subcommand)]
    pub command: Commands,
}

/// A command of the CLI.
#[derive(Subcommand)]
pub enum Commands {
    /// Run the daemon: the REST API on 127.0.0.1.
    Serve {
        /// The descriptors that the old daemon gives to this process at a restart: 4 numbers
        /// separated by commas. Only the daemon writes this option. A user does not write it.
        #[arg(long, hide = true, value_name = "FDS")]
        handover: Option<String>,
    },
    /// Read the config file again: the daemon applies the new values.
    Reload,
    /// Restart the daemon. The new daemon keeps the two ports open: no client gets a refused
    /// connection during the restart. The command gives its answer when the new daemon serves.
    Restart,
    /// Show the pid of the daemon and the state of its last restart.
    Status,
    /// Print what this Nazarick knows: the kinds, the relation types, the projects.
    Describe,
    /// Print the skill page of Nazarick (the text of skills/nazarick/SKILL.md).
    Skill {
        /// Write the text to a file, not on stdout.
        #[arg(long)]
        write: bool,
        /// The path of the file with --write. The default is skills/nazarick/SKILL.md.
        #[arg(long, value_name = "PATH", default_value = nazarick_app::use_cases::skill::DEFAULT_SKILL_PATH)]
        out: String,
    },
    /// Make, release and show identities.
    Identity {
        /// The operation on the identities.
        #[command(subcommand)]
        command: IdentityCommand,
    },
    /// List the gates.
    Gates {
        /// The state of the gates: open, released, discarded or merged. Without it, the command
        /// lists each gate.
        #[arg(long)]
        state: Option<String>,
        /// A branch. The command lists only the gates that an identity of that branch picked.
        #[arg(long)]
        branch: Option<String>,
    },
    /// Release gates.
    Release {
        /// The labels of the gates. Each gate must exist and be open.
        #[arg(value_name = "GATE", required = true)]
        gates: Vec<String>,
    },
    /// Discard gates: list their blocks, or delete them.
    Discard {
        /// The labels of the gates. Each gate must exist and be open.
        #[arg(value_name = "GATE", required = true)]
        gates: Vec<String>,
        /// Delete the blocks of the gates. Without it, the command only lists them.
        #[arg(long)]
        apply: bool,
    },
    /// Rename a gate.
    RenameGate {
        /// The label of the gate. It must exist and be open.
        from: String,
        /// The new label. It must be open or new.
        to: String,
    },
    /// Search the pages of the items of some kinds.
    Search {
        /// The text of the query. A phrase in quotes is one argument.
        #[arg(value_name = "QUERY")]
        query: String,
        /// The kinds of the items: a list separated by commas, for example `task,plan`.
        #[arg(long, value_name = "LIST")]
        kinds: String,
        /// The names of the projects: a list separated by commas.
        #[arg(long, value_name = "LIST")]
        project: Option<String>,
        /// The filter of the status: active (the default), all, or a list of statuses
        /// separated by commas.
        #[arg(long)]
        status: Option<String>,
        /// A tag that the items have. The option can come many times.
        #[arg(long, value_name = "TAG")]
        tag: Vec<String>,
        /// A mention that the blocks have. The option can come many times.
        #[arg(long, value_name = "MENTION")]
        mentions: Vec<String>,
        /// The id of an item. The search gives only the items that have a relation with it.
        #[arg(long, value_name = "ID")]
        related_to: Option<i64>,
        /// The type of the relations of `--related-to`. The option needs `--related-to`.
        #[arg(long, value_name = "TYPE", requires = "related_to")]
        related_type: Option<String>,
        /// The items that changed after this time: RFC 3339 or a date.
        #[arg(long, value_name = "TIME")]
        updated_after: Option<String>,
        /// The items that changed before this time: RFC 3339 or a date.
        #[arg(long, value_name = "TIME")]
        updated_before: Option<String>,
        /// The maximum number of blocks in the answer: 20 by default, 100 at most.
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..=100))]
        limit: Option<u32>,
    },
    /// Answer a question from the pages of the items.
    Ask {
        /// The question. A phrase in quotes is one argument.
        #[arg(value_name = "QUESTION")]
        question: String,
        /// The kinds of the items: a list separated by commas, for example `task,plan`.
        /// Without it, the command uses each kind.
        #[arg(long, value_name = "LIST")]
        kinds: Option<String>,
        /// The names of the projects: a list separated by commas.
        #[arg(long, value_name = "LIST")]
        project: Option<String>,
        /// The maximum number of blocks in the answer: `ask.max_blocks` of the config by
        /// default, 100 at most.
        #[arg(long, value_name = "N")]
        limit: Option<u32>,
    },
    /// List the items of a kind, without their pages.
    List {
        /// The kind of the items: task, plan, ticket, branch, pr, memory, skill or doc.
        #[arg(long, value_name = "KIND")]
        kind: String,
        /// The name of a project. The command lists only the items of that project.
        #[arg(long)]
        project: Option<String>,
        /// The filter of the status: active (the default), all, or a list of statuses
        /// separated by commas.
        #[arg(long)]
        status: Option<String>,
        /// A tag that the items have. The option can come many times.
        #[arg(long, value_name = "TAG")]
        tag: Vec<String>,
        /// The id of an item, or <type>:<id>. The command lists only the items that have a
        /// relation (of that type) with that item.
        #[arg(long, value_name = "ITEM")]
        related_to: Option<String>,
        /// The items with a count of tokens at or above this number.
        #[arg(long, value_name = "N")]
        min_tokens: Option<u32>,
        /// The maximum number of items: 100 by default, 1000 at most.
        #[arg(long)]
        limit: Option<u32>,
        /// The order of the items: updated_desc (the default), updated_asc, title_asc,
        /// title_desc, status, tokens_desc or tokens_asc.
        #[arg(long)]
        sort: Option<String>,
    },
    /// Show an item with its page.
    Show {
        /// The id of the item, or its slug.
        #[arg(value_name = "ID-OR-SLUG")]
        item: String,
        /// The format of the page: markdown (the default), blocks or clean.
        #[arg(long)]
        format: Option<String>,
        /// Add the history of the item, the newest entry first.
        #[arg(long)]
        history: bool,
        /// The name of a project, when the item is a slug that is in more than one project.
        #[arg(long)]
        project: Option<String>,
    },
    /// Edit an item in your editor.
    Edit {
        /// The id of the item, or its slug.
        #[arg(value_name = "ID-OR-SLUG")]
        item: String,
        /// The command of the editor. The default is the environment variable EDITOR.
        #[arg(long)]
        editor: Option<String>,
        /// Apply a file of an edit that exists, without the editor.
        #[arg(long)]
        from: Option<std::path::PathBuf>,
        /// The name of a project, when the item is a slug that is in more than one project.
        #[arg(long)]
        project: Option<String>,
    },
    /// Make an item in your editor.
    New {
        /// The kind of the new item.
        kind: String,
        /// The command of the editor. The default is the environment variable EDITOR.
        #[arg(long)]
        editor: Option<String>,
    },
    /// Show the items that are reachable from an item, and the relations between them.
    Graph {
        /// The id of the item, or its slug.
        #[arg(value_name = "ID-OR-SLUG")]
        item: String,
        /// The number of steps: 1 by default, 3 at most.
        #[arg(long)]
        depth: Option<u8>,
        /// The name of a project, when the item is a slug that is in more than one project.
        #[arg(long)]
        project: Option<String>,
    },
    /// Print the entries of the history, the newest entry first.
    History {
        /// The id of the item of the entries.
        #[arg(long)]
        item: Option<i64>,
        /// The name of the identity of the entries.
        #[arg(long)]
        identity: Option<String>,
        /// The time of the first entry: RFC 3339 or a date.
        #[arg(long)]
        since: Option<String>,
        /// The maximum number of entries.
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Import the files of a source of the config.
    Import {
        /// The name of the source in `sources` of the config.
        source: String,
        /// The run changes nothing.
        #[arg(long)]
        dry_run: bool,
        /// An item that exists is replaced whole by its file.
        #[arg(long)]
        replace: bool,
    },
    /// Export the items with a profile of the config.
    Export {
        /// The name of the profile in `exports` of the config.
        profile: String,
        /// The blocks with a gate stay in the files.
        #[arg(long)]
        include_phantom: bool,
        /// The files of the previous manifest that this run does not keep are deleted.
        #[arg(long)]
        prune: bool,
        /// The run writes nothing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Restore the items to their state at a time, or replace the database with a snapshot.
    #[command(group(clap::ArgGroup::new("target").required(true).args(["to", "snapshot"])))]
    Restore {
        /// The time of the target state: RFC 3339 or a date.
        #[arg(long, value_name = "TIME", conflicts_with = "snapshot")]
        to: Option<String>,
        /// The item to restore. Without it, the command covers each item.
        #[arg(long, value_name = "ID", requires = "to")]
        item: Option<i64>,
        /// Apply the plan. Without it, the command only shows the plan.
        #[arg(long, requires = "to")]
        apply: bool,
        /// The path of a snapshot file. The daemon must be stopped.
        #[arg(long, value_name = "FILE", conflicts_with_all = ["item", "apply"])]
        snapshot: Option<PathBuf>,
    },
    /// Reverse the history entries of one identity from a time.
    Undo {
        /// The name of the identity.
        #[arg(long)]
        identity: String,
        /// The time of the first entry: RFC 3339 or a date.
        #[arg(long)]
        since: String,
        /// Apply the plan. Without it, the command only shows the plan.
        #[arg(long)]
        apply: bool,
    },
    /// Make a snapshot of the database.
    Snapshot,
    /// List the snapshots, the newest first.
    Snapshots,
    /// Remove the deleted items with their blocks, relations and history rows.
    Purge {
        /// Remove the items. Without it, the command only shows the plan.
        #[arg(long)]
        apply: bool,
    },
}

/// An operation on the identities.
#[derive(Subcommand)]
pub enum IdentityCommand {
    /// Make a token for an agent.
    Issue {
        /// The name of the agent.
        #[arg(long)]
        name: String,
        /// The workspace of the identity.
        #[arg(long)]
        workspace: String,
        /// The branch of the identity.
        #[arg(long)]
        branch: String,
        /// The name of the project. Without it, Nazarick uses the project that has the
        /// workspace.
        #[arg(long)]
        project: Option<String>,
        /// The label of the gate. It is mandatory on a branch that is not a trunk.
        #[arg(long)]
        gate: Option<String>,
    },
    /// Release the identities of a name, or the identity of a token (admin).
    Release {
        /// A name: Nazarick releases each identity with that name. A token: Nazarick releases
        /// that identity.
        target: String,
    },
    /// Show the identity of a token, or the human identity.
    Whoami {
        /// The token of an agent. Without it, the command shows the human identity. A token
        /// is base64url, so it can start with a hyphen: its value is never an option.
        #[arg(long, allow_hyphen_values = true)]
        token: Option<String>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// The command of a command line. A command line that clap refuses makes the test fail.
    fn command(arguments: &[&str]) -> Commands {
        let command_line = std::iter::once("nazarick-ctl").chain(arguments.iter().copied());
        Cli::try_parse_from(command_line)
            .unwrap_or_else(|error| panic!("{error}"))
            .command
    }

    #[test]
    fn reload_has_no_option() {
        assert!(matches!(command(&["reload"]), Commands::Reload));
        let cli = Cli::try_parse_from(["nazarick-ctl", "--json", "reload"]).expect("the parse");
        assert!(matches!(cli.command, Commands::Reload));
        assert!(cli.json);
    }

    #[test]
    fn restart_and_status_take_no_argument() {
        assert!(matches!(command(&["restart"]), Commands::Restart));
        assert!(matches!(command(&["status"]), Commands::Status));
        assert!(Cli::try_parse_from(["nazarick-ctl", "restart", "now"]).is_err());
    }

    #[test]
    fn serve_reads_the_descriptors_of_a_handover() {
        match command(&["serve", "--handover", "3,4,5,6"]) {
            Commands::Serve { handover } => assert_eq!(handover.as_deref(), Some("3,4,5,6")),
            _ => panic!("The command is not `serve`."),
        }
        match command(&["serve"]) {
            Commands::Serve { handover } => assert_eq!(handover, None),
            _ => panic!("The command is not `serve`."),
        }
    }

    #[test]
    fn gates_reads_the_state_and_the_branch() {
        match command(&["gates", "--state", "open", "--branch", "main"]) {
            Commands::Gates { state, branch } => {
                assert_eq!(state.as_deref(), Some("open"));
                assert_eq!(branch.as_deref(), Some("main"));
            }
            _ => panic!("The command is not `gates`."),
        }
    }

    #[test]
    fn release_and_discard_need_one_gate_or_more() {
        assert!(Cli::try_parse_from(["nazarick-ctl", "release"]).is_err());
        assert!(Cli::try_parse_from(["nazarick-ctl", "discard"]).is_err());
    }

    #[test]
    fn release_and_discard_read_the_labels_of_the_gates() {
        match command(&["release", "a", "b"]) {
            Commands::Release { gates } => assert_eq!(gates, vec!["a", "b"]),
            _ => panic!("The command is not `release`."),
        }
        match command(&["discard", "a", "b", "--apply"]) {
            Commands::Discard { gates, apply } => {
                assert_eq!(gates, vec!["a", "b"]);
                assert!(apply);
            }
            _ => panic!("The command is not `discard`."),
        }
    }

    #[test]
    fn discard_changes_nothing_without_apply() {
        match command(&["discard", "a"]) {
            Commands::Discard { apply, .. } => assert!(!apply),
            _ => panic!("The command is not `discard`."),
        }
    }

    #[test]
    fn rename_gate_reads_the_two_labels() {
        match command(&["rename-gate", "from", "to"]) {
            Commands::RenameGate { from, to } => {
                assert_eq!(from, "from");
                assert_eq!(to, "to");
            }
            _ => panic!("The command is not `rename-gate`."),
        }
    }

    #[test]
    fn whoami_reads_a_token_that_starts_with_a_hyphen() {
        match command(&["identity", "whoami", "--token", "-Dabc"]) {
            Commands::Identity {
                command: IdentityCommand::Whoami { token },
            } => assert_eq!(token.as_deref(), Some("-Dabc")),
            _ => panic!("The command is not `identity whoami`."),
        }
    }

    #[test]
    fn history_reads_its_four_options() {
        match command(&[
            "history",
            "--item",
            "12",
            "--identity",
            "agent",
            "--since",
            "2026-11-26",
            "--limit",
            "5",
        ]) {
            Commands::History {
                item,
                identity,
                since,
                limit,
            } => {
                assert_eq!(item, Some(12));
                assert_eq!(identity.as_deref(), Some("agent"));
                assert_eq!(since.as_deref(), Some("2026-11-26"));
                assert_eq!(limit, Some(5));
            }
            _ => panic!("The command is not `history`."),
        }
    }

    #[test]
    fn export_reads_the_profile_and_its_three_options() {
        match command(&[
            "export",
            "demo",
            "--include-phantom",
            "--prune",
            "--dry-run",
        ]) {
            Commands::Export {
                profile,
                include_phantom,
                prune,
                dry_run,
            } => {
                assert_eq!(profile, "demo");
                assert!(include_phantom && prune && dry_run);
            }
            _ => panic!("The command is not `export`."),
        }
        match command(&["export", "demo"]) {
            Commands::Export {
                include_phantom,
                prune,
                dry_run,
                ..
            } => assert!(!include_phantom && !prune && !dry_run),
            _ => panic!("The command is not `export`."),
        }
    }

    #[test]
    fn import_reads_the_source_and_its_two_options() {
        match command(&["import", "full", "--dry-run", "--replace"]) {
            Commands::Import {
                source,
                dry_run,
                replace,
            } => {
                assert_eq!(source, "full");
                assert!(dry_run && replace);
            }
            _ => panic!("The command is not `import`."),
        }
    }

    #[test]
    fn export_and_import_need_a_name() {
        assert!(Cli::try_parse_from(["nazarick-ctl", "export"]).is_err());
        assert!(Cli::try_parse_from(["nazarick-ctl", "import"]).is_err());
    }

    #[test]
    fn restore_needs_to_or_a_snapshot_and_never_both() {
        assert!(Cli::try_parse_from(["nazarick-ctl", "restore"]).is_err());
        assert!(
            Cli::try_parse_from([
                "nazarick-ctl",
                "restore",
                "--to",
                "2026-01-01",
                "--snapshot",
                "s"
            ])
            .is_err()
        );
        assert!(
            Cli::try_parse_from(["nazarick-ctl", "restore", "--snapshot", "s", "--apply"]).is_err()
        );
        match command(&["restore", "--to", "2026-01-01", "--item", "4", "--apply"]) {
            Commands::Restore {
                to,
                item,
                apply,
                snapshot,
            } => {
                assert_eq!(to.as_deref(), Some("2026-01-01"));
                assert_eq!(item, Some(4));
                assert!(apply);
                assert_eq!(snapshot, None);
            }
            _ => panic!("The command is not `restore`."),
        }
        match command(&["restore", "--snapshot", "snap.db"]) {
            Commands::Restore { snapshot, .. } => {
                assert_eq!(snapshot.as_deref(), Some(Path::new("snap.db")));
            }
            _ => panic!("The command is not `restore`."),
        }
    }

    #[test]
    fn undo_snapshot_snapshots_and_purge_read_their_options() {
        match command(&[
            "undo",
            "--identity",
            "a",
            "--since",
            "2026-01-01",
            "--apply",
        ]) {
            Commands::Undo {
                identity,
                since,
                apply,
            } => {
                assert_eq!(identity, "a");
                assert_eq!(since, "2026-01-01");
                assert!(apply);
            }
            _ => panic!("The command is not `undo`."),
        }
        assert!(matches!(command(&["snapshot"]), Commands::Snapshot));
        assert!(matches!(command(&["snapshots"]), Commands::Snapshots));
        assert!(matches!(
            command(&["purge"]),
            Commands::Purge { apply: false }
        ));
        assert!(matches!(
            command(&["purge", "--apply"]),
            Commands::Purge { apply: true }
        ));
        assert!(Cli::try_parse_from(["nazarick-ctl", "undo", "--identity", "a"]).is_err());
    }

    #[test]
    fn list_reads_its_eight_options() {
        match command(&[
            "list",
            "--kind",
            "task",
            "--project",
            "nazarick",
            "--status",
            "all",
            "--tag",
            "a",
            "--tag",
            "b",
            "--related-to",
            "parent:7",
            "--min-tokens",
            "500",
            "--limit",
            "5",
            "--sort",
            "title_asc",
        ]) {
            Commands::List {
                kind,
                project,
                status,
                tag,
                related_to,
                min_tokens,
                limit,
                sort,
            } => {
                assert_eq!(kind, "task");
                assert_eq!(project.as_deref(), Some("nazarick"));
                assert_eq!(status.as_deref(), Some("all"));
                assert_eq!(tag, vec!["a", "b"]);
                assert_eq!(related_to.as_deref(), Some("parent:7"));
                assert_eq!(min_tokens, Some(500));
                assert_eq!(limit, Some(5));
                assert_eq!(sort.as_deref(), Some("title_asc"));
            }
            _ => panic!("The command is not `list`."),
        }
    }

    #[test]
    fn search_reads_its_options() {
        match command(&[
            "search",
            "only one",
            "--kinds",
            "task,plan",
            "--project",
            "nazarick",
            "--status",
            "all",
            "--tag",
            "a",
            "--mentions",
            "m1",
            "--related-to",
            "7",
            "--related-type",
            "parent",
            "--updated-after",
            "2026-11-26",
            "--updated-before",
            "2026-11-27T10:00:00Z",
            "--limit",
            "5",
        ]) {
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
            } => {
                assert_eq!(query, "only one");
                assert_eq!(kinds, "task,plan");
                assert_eq!(project.as_deref(), Some("nazarick"));
                assert_eq!(status.as_deref(), Some("all"));
                assert_eq!(tag, vec!["a"]);
                assert_eq!(mentions, vec!["m1"]);
                assert_eq!(related_to, Some(7));
                assert_eq!(related_type.as_deref(), Some("parent"));
                assert_eq!(updated_after.as_deref(), Some("2026-11-26"));
                assert_eq!(updated_before.as_deref(), Some("2026-11-27T10:00:00Z"));
                assert_eq!(limit, Some(5));
            }
            _ => panic!("The command is not `search`."),
        }
    }

    #[test]
    fn search_needs_the_query_and_the_kinds() {
        assert!(Cli::try_parse_from(["nazarick-ctl", "search", "x"]).is_err());
        assert!(Cli::try_parse_from(["nazarick-ctl", "search", "--kinds", "task"]).is_err());
    }

    #[test]
    fn search_refuses_a_limit_out_of_the_range_and_a_related_type_alone() {
        for limit in ["0", "101", "abc", "-1"] {
            assert!(
                Cli::try_parse_from([
                    "nazarick-ctl",
                    "search",
                    "x",
                    "--kinds",
                    "task",
                    "--limit",
                    limit
                ])
                .is_err(),
                "{limit}"
            );
        }
        assert!(
            Cli::try_parse_from([
                "nazarick-ctl",
                "search",
                "x",
                "--kinds",
                "task",
                "--limit",
                "1"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "nazarick-ctl",
                "search",
                "x",
                "--kinds",
                "task",
                "--limit",
                "100"
            ])
            .is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "nazarick-ctl",
                "search",
                "x",
                "--kinds",
                "task",
                "--related-type",
                "parent"
            ])
            .is_err()
        );
        assert!(
            Cli::try_parse_from([
                "nazarick-ctl",
                "search",
                "x",
                "--kinds",
                "task",
                "--related-to",
                "abc"
            ])
            .is_err()
        );
    }

    #[test]
    fn ask_reads_the_question_and_its_options() {
        match command(&[
            "ask",
            "only one",
            "--kinds",
            "task,plan",
            "--project",
            "nazarick",
            "--limit",
            "5",
        ]) {
            Commands::Ask {
                question,
                kinds,
                project,
                limit,
            } => {
                assert_eq!(question, "only one");
                assert_eq!(kinds.as_deref(), Some("task,plan"));
                assert_eq!(project.as_deref(), Some("nazarick"));
                assert_eq!(limit, Some(5));
            }
            _ => panic!("The command is not `ask`."),
        }
        // Each option is optional; the limit is a number of the command line only.
        match command(&["ask", "x"]) {
            Commands::Ask {
                question,
                kinds,
                project,
                limit,
            } => {
                assert_eq!(question, "x");
                assert!(kinds.is_none() && project.is_none() && limit.is_none());
            }
            _ => panic!("The command is not `ask`."),
        }
        assert!(Cli::try_parse_from(["nazarick-ctl", "ask"]).is_err());
        assert!(Cli::try_parse_from(["nazarick-ctl", "ask", "x", "--limit", "abc"]).is_err());
        assert!(Cli::try_parse_from(["nazarick-ctl", "asks", "x"]).is_err());
    }

    #[test]
    fn list_needs_the_kind() {
        assert!(Cli::try_parse_from(["nazarick-ctl", "list"]).is_err());
    }

    #[test]
    fn show_reads_the_item_the_format_and_the_flag_of_the_history() {
        match command(&["show", "12", "--format", "blocks", "--history"]) {
            Commands::Show {
                item,
                format,
                history,
                project: _,
            } => {
                assert_eq!(item, "12");
                assert_eq!(format.as_deref(), Some("blocks"));
                assert!(history);
            }
            _ => panic!("The command is not `show`."),
        }
        match command(&["show", "do-the-thing", "--project", "sample_app"]) {
            Commands::Show {
                item,
                format,
                history,
                project,
            } => {
                assert_eq!(item, "do-the-thing");
                assert_eq!(format, None);
                assert!(!history);
                assert_eq!(project.as_deref(), Some("sample_app"));
            }
            _ => panic!("The command is not `show`."),
        }
        match command(&["show", "do-the-thing"]) {
            Commands::Show {
                item,
                format,
                history,
                project,
            } => {
                assert_eq!(item, "do-the-thing");
                assert_eq!(format, None);
                assert!(!history);
                assert_eq!(project, None);
            }
            _ => panic!("The command is not `show`."),
        }
    }

    #[test]
    fn edit_reads_the_item_the_editor_the_file_and_the_project() {
        match command(&["edit", "12", "--editor", "vim", "--from", "kept.md"]) {
            Commands::Edit {
                item, editor, from, ..
            } => {
                assert_eq!(item, "12");
                assert_eq!(editor.as_deref(), Some("vim"));
                assert_eq!(from.as_deref(), Some(std::path::Path::new("kept.md")));
            }
            _ => panic!("The command is not `edit`."),
        }
        match command(&["edit", "do-the-thing", "--project", "sample_app"]) {
            Commands::Edit {
                item,
                editor,
                from,
                project,
            } => {
                assert_eq!(item, "do-the-thing");
                assert_eq!(editor, None);
                assert_eq!(from, None);
                assert_eq!(project.as_deref(), Some("sample_app"));
            }
            _ => panic!("The command is not `edit`."),
        }
    }

    #[test]
    fn new_reads_the_kind_and_the_editor() {
        match command(&["new", "memory", "--editor", "code --wait"]) {
            Commands::New { kind, editor } => {
                assert_eq!(kind, "memory");
                assert_eq!(editor.as_deref(), Some("code --wait"));
            }
            _ => panic!("The command is not `new`."),
        }
    }

    #[test]
    fn graph_reads_the_item_the_depth_and_the_project() {
        match command(&["graph", "12", "--depth", "2", "--project", "sample_app"]) {
            Commands::Graph {
                item,
                depth,
                project,
            } => {
                assert_eq!(item, "12");
                assert_eq!(depth, Some(2));
                assert_eq!(project.as_deref(), Some("sample_app"));
            }
            _ => panic!("The command is not `graph`."),
        }
        match command(&["graph", "12"]) {
            Commands::Graph {
                item,
                depth,
                project,
            } => {
                assert_eq!(item, "12");
                assert_eq!(depth, None);
                assert_eq!(project, None);
            }
            _ => panic!("The command is not `graph`."),
        }
    }
}
