//! The integration tests of the commands `edit` and `new` (the plan of phase 10): each test
//! runs the real binary and the real daemon. The CLI has one mode today (the amendment of
//! 2026-11-28): the command sends its calls to the daemon. Thus the case "Remote mode" of
//! the plan is the mode of each test here, and one test checks that `edit` gives
//! `unavailable` when the daemon does not run.
//!
//! The editor of each test is a script of the temporary directory, with the mode `0755`: the
//! tests never run the editor of the user.

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use assert_cmd::cargo::cargo_bin;
use common::{Daemon, Run, Setup, assert_failed, assert_unavailable, seed};
use nazarick_app::caller::Caller;
use nazarick_app::clock::SystemClock;
use nazarick_app::dto::{
    GetItemRequest, GetItemResponse, IdentityRequest, InsertPoint, ItemFormat, Operation,
    UpdateItemRequest,
};
use nazarick_app::use_cases::UseCases;
use nazarick_app::use_cases::auth::authenticate;
use serde_json::Value;
use std::sync::Arc;

/// The text of the first paragraph of the item `First task` of [`seed`].
const FIRST_PARAGRAPH: &str = "First paragraph.";

/// Makes a script `name` with the lines `lines` in the temporary directory, with the mode
/// `0755`. The path of the file is `$1` for the script.
fn script(setup: &Setup, name: &str, lines: &[&str]) -> PathBuf {
    let path = setup.dir.path().join(name);
    let text = format!("#!/bin/sh\n{}\n", lines.join("\n"));
    std::fs::write(&path, text).expect("the script of the editor is written");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
        .expect("the mode of the script");
    path
}

/// Runs the binary with `EDITOR` = the script `editor` (an empty text gives an empty
/// `EDITOR`).
fn run_with_editor(setup: &Setup, editor: &str, args: &[&str]) -> Run {
    let editor = editor.to_string();
    let mut command = setup.cmd(args);
    command.env("EDITOR", editor);
    let output = command.output().expect("the binary runs");
    Run::from_output(&output)
}

/// The script `editor` as a path for `--editor`.
fn editor_command(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// The item `id` with its blocks, through the daemon.
fn item(setup: &Setup, id: i64) -> Value {
    setup.json(&["show", &id.to_string(), "--format", "blocks"])
}

/// The paths of the files of the directory of the edits, sorted.
fn edit_files(setup: &Setup) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(setup.data_dir.join("edit"))
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// The only file of the directory of the edits.
fn the_edit_file(setup: &Setup) -> PathBuf {
    let files = edit_files(setup);
    assert_eq!(files.len(), 1, "the files of the edit: {files:?}");
    setup.data_dir.join("edit").join(&files[0])
}

/// An agent `bot` on the branch `feature` with the gate `g-edit`, as [`authenticate`] gives
/// it. The daemon must not run.
fn agent(setup: &Setup) -> Caller {
    let use_cases = open_store(setup);
    let request = IdentityRequest {
        name: "bot".to_string(),
        workspace: "ws-naz".to_string(),
        branch: "feature".to_string(),
        project: None,
        gate: Some("g-edit".to_string()),
    };
    let response = use_cases
        .identity(request)
        .expect("identity makes the agent");
    authenticate(&use_cases, &response.token).expect("the token of the agent")
}

/// Opens the store of the test, as [`seed`] does. The daemon must not run.
fn open_store(setup: &Setup) -> UseCases {
    UseCases::open_configured(setup.config(), Arc::new(SystemClock::new()), "tester")
        .expect("the store opens")
}

#[test]
fn edit_appends_a_paragraph() {
    let setup = Setup::new();
    let seed = seed(&setup);
    let daemon = Daemon::start(&setup);
    // The ticket has no relation: the section of the relations is not in its file.
    let id = seed.ticket.to_string();
    let editor = script(
        &setup,
        "append.sh",
        &["printf '\\nNew paragraph.\\n' >> \"$1\""],
    );

    let run = run_with_editor(&setup, &editor_command(&editor), &["edit", &id]);

    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("Updated"), "{}", run.stdout);
    let item = item(&setup, seed.ticket);
    let blocks = item["blocks"].as_array().expect("the blocks");
    assert_eq!(blocks.len(), 2, "{item}");
    assert_eq!(blocks[0]["markdown"], "The body of the ticket.");
    assert_eq!(blocks[1]["markdown"], "New paragraph.");
    assert_eq!(item["version"], 2);
    // The file of the edit is gone.
    assert!(edit_files(&setup).is_empty(), "the files stay");
    daemon.stop();
}

#[test]
fn a_paragraph_after_the_section_of_the_relations_gives_an_error_and_nothing_changes() {
    let setup = Setup::new();
    let seed = seed(&setup);
    let daemon = Daemon::start(&setup);
    // The item `First task` has an incoming relation: its file ends with the section.
    let id = seed.first.to_string();
    let editor = script(
        &setup,
        "append.sh",
        &["printf 'New at the end.\\n' >> \"$1\""],
    );

    let run = run_with_editor(&setup, &editor_command(&editor), &["edit", &id]);

    assert_failed(&run, &["edit"]);
    assert!(
        run.stderr.contains(
            "the text after the relations marker is not a block of the item: put the new \
             blocks before the line <!-- nz-relations -->"
        ),
        "{}",
        run.stderr
    );
    assert_eq!(item(&setup, seed.first)["version"], 1);
    // The file stays: the user moves the line before the section.
    let path = the_edit_file(&setup);
    assert!(path.exists(), "the file is gone");
    daemon.stop();
}

#[test]
fn edit_changes_a_paragraph_and_keeps_the_gate() {
    let setup = Setup::new();
    let seed = seed(&setup);
    // A block with a gate: the agent writes it.
    {
        let use_cases = open_store(&setup);
        let agent = agent(&setup);
        let GetItemResponse::Full(page) = use_cases
            .get_item(
                &Caller::HUMAN,
                GetItemRequest {
                    item: seed.first.to_string(),
                    format: ItemFormat::Blocks,
                    history: false,
                    project: None,
                },
            )
            .expect("the item")
        else {
            panic!("The format `blocks` gave `markdown`.");
        };
        use_cases
            .update_item(
                &agent,
                UpdateItemRequest {
                    id: page.id,
                    expected_version: page.version,
                    ops: vec![Operation::InsertBlocks {
                        after: InsertPoint::End,
                        markdown: "Gated paragraph.".to_string(),
                    }],
                },
            )
            .expect("the agent adds a block");
        drop(use_cases);
    }
    let daemon = Daemon::start(&setup);
    let gated = item(&setup, seed.first);
    let gated_block = gated["blocks"]
        .as_array()
        .expect("the blocks")
        .iter()
        .find(|block| block["gate"] == "g-edit")
        .cloned()
        .expect("the gated block");
    let editor = script(
        &setup,
        "change.sh",
        &["sed -i '' 's/First paragraph\\./First paragraph changed./' \"$1\""],
    );

    let run = run_with_editor(
        &setup,
        &editor_command(&editor),
        &["edit", &seed.first.to_string()],
    );

    assert_eq!(run.code, 0, "{}", run.stderr);
    let after = item(&setup, seed.first);
    let blocks = after["blocks"].as_array().expect("the blocks");
    let changed = blocks
        .iter()
        .find(|block| block["markdown"] == "First paragraph changed.")
        .expect("the changed block");
    // The block has the same id.
    let before_block = gated["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|block| block["markdown"] == FIRST_PARAGRAPH)
        .expect("the first paragraph")
        .clone();
    assert_eq!(changed["id"], before_block["id"]);
    // The gate of the gated block stays.
    let still = blocks
        .iter()
        .find(|block| block["id"] == gated_block["id"])
        .expect("the gated block stays");
    assert_eq!(still["gate"], "g-edit");
    assert!(edit_files(&setup).is_empty(), "the files stay");
    daemon.stop();
}

#[test]
fn edit_with_a_file_that_does_not_change_answers_nothing_to_do() {
    let setup = Setup::new();
    let seed = seed(&setup);
    let daemon = Daemon::start(&setup);
    let editor = script(&setup, "nothing.sh", &[":"]);

    let before = item(&setup, seed.first)["version"].clone();
    let run = run_with_editor(
        &setup,
        &editor_command(&editor),
        &["edit", &seed.first.to_string()],
    );

    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "Nothing to do.\n");
    assert_eq!(item(&setup, seed.first)["version"], before);
    daemon.stop();
}

#[test]
fn an_empty_editor_gives_the_instruction() {
    let setup = Setup::new();
    let seed = seed(&setup);
    let daemon = Daemon::start(&setup);
    let run = run_with_editor(&setup, "", &["edit", &seed.first.to_string()]);

    assert_failed(&run, &["edit"]);
    assert!(
        run.stderr.contains(
            "EDITOR is empty. Set it, for example: export EDITOR=vim, or use --editor <command>."
        ),
        "{}",
        run.stderr
    );
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    daemon.stop();
}

#[test]
fn an_editor_that_exits_with_a_status_gives_the_status_and_the_path() {
    let setup = Setup::new();
    let seed = seed(&setup);
    let daemon = Daemon::start(&setup);
    let editor = script(&setup, "fail.sh", &["exit 3"]);

    let run = run_with_editor(
        &setup,
        &editor_command(&editor),
        &["edit", &seed.first.to_string()],
    );

    assert_failed(&run, &["edit"]);
    let path = the_edit_file(&setup);
    let expected = format!(
        "The editor exited with status 3. The file is at {}.",
        path.display()
    );
    assert!(run.stderr.contains(&expected), "{}", run.stderr);
    daemon.stop();
}

/// Makes an item of the kind `ticket` with the page `First.` and `Second.` through
/// `nazarick new`. The result is its id.
fn new_ticket(setup: &Setup) -> i64 {
    let editor = script(
        setup,
        "new.sh",
        &[
            "sed -i '' 's/^title:.*/title: Two paragraphs/' \"$1\"",
            "printf 'First.\\n\\nSecond.\\n' >> \"$1\"",
        ],
    );
    let run = run_with_editor(setup, &editor_command(&editor), &["new", "ticket"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    run.stdout
        .split_whitespace()
        .next()
        .expect("the id")
        .parse()
        .expect("the id is a number")
}

/// The Markdown of the blocks of the item `id`, in the order of the page.
fn texts(item: &Value) -> Vec<&str> {
    item["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|block| block["markdown"].as_str().unwrap())
        .collect()
}

/// The edit that fails after its change: the script changes `old` to `new` in the file,
/// then exits with the status 3. The result is a copy of the file, in `kept.md`.
fn file_of_a_failed_edit(setup: &Setup, id: i64, old: &str, new: &str) -> String {
    let failing = script(
        setup,
        "change_and_fail.sh",
        &[&format!("sed -i '' 's/{old}/{new}/' \"$1\""), "exit 3"],
    );
    let run = run_with_editor(setup, &editor_command(&failing), &["edit", &id.to_string()]);
    assert_failed(&run, &["edit"]);
    let path = the_edit_file(setup);
    let text = std::fs::read_to_string(&path).expect("the file stays");
    assert!(text.contains(new), "the file keeps the change: {text}");
    let kept = setup.dir.path().join("kept.md");
    std::fs::write(&kept, &text).expect("the copy of the file");
    kept.to_string_lossy().into_owned()
}

#[test]
fn edit_with_from_keeps_the_changes_that_came_after_the_file() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let id = new_ticket(&setup);
    // The file (made from the version 1) changes the first paragraph.
    let kept = file_of_a_failed_edit(&setup, id, "First\\.", "First changed.");
    assert_eq!(item(&setup, id)["version"], 1);

    // Another call adds a block and changes the other block.
    let other = script(
        &setup,
        "other_call.sh",
        &[
            "sed -i '' 's/Second\\./Second changed./' \"$1\"",
            "printf '\\nThird.\\n' >> \"$1\"",
        ],
    );
    let run = run_with_editor(&setup, &editor_command(&other), &["edit", &id.to_string()]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(item(&setup, id)["version"], 2);

    // `--from` applies the change of the file on the current version: the item has the
    // three changes.
    let run = setup.run(&["edit", &id.to_string(), "--from", &kept]);

    assert_eq!(run.code, 0, "{}", run.stderr);
    let after = item(&setup, id);
    assert_eq!(after["version"], 3, "{after}");
    assert_eq!(
        texts(&after),
        ["First changed.", "Second changed.", "Third."],
        "{after}"
    );
    // The file of `--from` is not the file of the edit: it stays.
    assert!(std::path::Path::new(&kept).exists(), "the file is gone");
    assert!(edit_files(&setup).is_empty(), "the files of the edit stay");
    daemon.stop();
}

#[test]
fn edit_with_from_keeps_the_change_of_the_other_call_on_the_same_block() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let id = new_ticket(&setup);
    // The file changes the first paragraph.
    let kept = file_of_a_failed_edit(&setup, id, "First\\.", "By the file.");

    // Another call changes the same paragraph.
    let other = script(
        &setup,
        "other_call.sh",
        &["sed -i '' 's/First\\./By the other./' \"$1\""],
    );
    let run = run_with_editor(&setup, &editor_command(&other), &["edit", &id.to_string()]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let first_id = item(&setup, id)["blocks"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    // `--from` applies nothing of that block: the change of the other call stays, and the
    // output has the note.
    let run = setup.run(&["edit", &id.to_string(), "--from", &kept]);

    assert_eq!(run.code, 0, "{}", run.stderr);
    let after = item(&setup, id);
    assert_eq!(texts(&after), ["By the other.", "Second."], "{after}");
    assert_eq!(after["version"], 2, "{after}");
    let note = format!("block {first_id} changed in the meantime: the file does not change it");
    assert!(run.stderr.contains(&note), "{}", run.stderr);
    daemon.stop();
}

#[test]
fn edit_answers_conflict_when_the_item_changes_during_the_editor() {
    let setup = Setup::new();
    let seed = seed(&setup);
    let id = seed.ticket.to_string();
    let daemon = Daemon::start(&setup);
    // The editor keeps its change apart, changes the item through the daemon with a second
    // process (a new block), then puts its change back in the file, and exits with 0.
    let appending = script(
        &setup,
        "append.sh",
        &["printf '\\nNew paragraph.\\n' >> \"$1\""],
    );
    let binary = cargo_bin("nazarick-ctl").to_string_lossy().into_owned();
    let appending = appending.to_string_lossy().into_owned();
    let lines: Vec<String> = vec![
        "cp \"$1\" \"$1.mine\"".to_string(),
        "sed -i '' 's/The body of the ticket\\./The body changed./' \"$1.mine\"".to_string(),
        // The nested edit writes the same file, applies its change, and removes the file.
        format!("'{binary}' edit {id} --editor '{appending}'"),
        "mv \"$1.mine\" \"$1\"".to_string(),
    ];
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let editor = script(&setup, "change_in_the_meantime.sh", &lines);

    let run = run_with_editor(&setup, &editor_command(&editor), &["edit", &id]);

    assert_failed(&run, &["edit"]);
    let path = the_edit_file(&setup);
    let expected = format!(
        "The item changed in the meantime (current version 2). The file is at {}. \
         Run: nazarick-ctl edit {id} --from {}",
        path.display(),
        path.display()
    );
    assert!(run.stderr.contains(&expected), "{}", run.stderr);
    // The file stays with the change; the item has the change of the other process only.
    let text = std::fs::read_to_string(&path).expect("the file stays");
    assert!(text.contains("The body changed."), "{text}");
    let after = item(&setup, seed.ticket);
    assert_eq!(after["version"], 2, "{after}");
    let texts: Vec<&str> = after["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|block| block["markdown"].as_str().unwrap())
        .collect();
    assert_eq!(
        texts,
        ["The body of the ticket.", "New paragraph."],
        "{after}"
    );
    daemon.stop();
}

#[test]
fn new_makes_an_item_with_the_first_status_and_the_blocks() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let editor = script(
        &setup,
        "new.sh",
        &[
            "sed -i '' 's/^title:.*/title: New note/' \"$1\"",
            "printf 'The paragraph.\\n' >> \"$1\"",
        ],
    );

    let run = run_with_editor(&setup, &editor_command(&editor), &["new", "memory"]);

    assert_eq!(run.code, 0, "{}", run.stderr);
    let id = run.stdout.split_whitespace().next().expect("the id");
    let list = setup.json(&["list", "--kind", "memory", "--status", "all"]);
    let items = list["items"].as_array().expect("the items");
    assert_eq!(items.len(), 1, "{list}");
    let item = setup.json(&["show", id, "--format", "blocks"]);
    let blocks = item["blocks"].as_array().expect("the blocks");
    assert_eq!(blocks.len(), 1, "{item}");
    assert_eq!(blocks[0]["markdown"], "The paragraph.");
    assert_eq!(item["title"], "New note");
    // The first status of the kind.
    let describe = setup.json(&["describe"]);
    let first = describe["kinds"]
        .as_array()
        .expect("the kinds")
        .iter()
        .find(|kind| kind["name"] == "memory")
        .expect("the kind memory")
        .clone();
    let status = first["statuses"][0].as_str().expect("the first status");
    assert_eq!(item["status"], status);
    let slug = run.stdout.split_whitespace().nth(1).expect("the slug");
    assert_eq!(item["slug"], slug);
    assert!(edit_files(&setup).is_empty(), "the files stay");
    daemon.stop();
}

#[test]
fn new_with_an_empty_title_gives_the_error_of_the_title() {
    let setup = Setup::new();
    let daemon = Daemon::start(&setup);
    let editor = script(&setup, "empty.sh", &["printf 'Body.\\n' >> \"$1\""]);

    let run = run_with_editor(&setup, &editor_command(&editor), &["new", "memory"]);

    assert_failed(&run, &["new"]);
    assert!(run.stderr.contains("the title is empty"), "{}", run.stderr);
    daemon.stop();
}

#[test]
fn edit_and_new_answer_unavailable_when_the_daemon_does_not_run() {
    // The CLI has one mode: the commands send their calls to the daemon.
    let setup = Setup::new();
    let seed = seed(&setup);
    let editor = script(&setup, "nothing.sh", &[":"]);

    let run = run_with_editor(
        &setup,
        &editor_command(&editor),
        &["edit", &seed.first.to_string()],
    );
    assert_unavailable(&run, &["edit"], &setup.address());
    let run = run_with_editor(&setup, &editor_command(&editor), &["new", "memory"]);
    assert_unavailable(&run, &["new"], &setup.address());
}
