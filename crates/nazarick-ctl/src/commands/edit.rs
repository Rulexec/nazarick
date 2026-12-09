//! The commands `edit <id-or-slug>` and `new <kind>` (FR-60).
//!
//! The command writes a template in the format `nazarick-full` (the flavor `plain`) to
//! `<data dir>/edit/`, runs the editor, parses the file, then sends one `update_item` or one
//! `create_item` to the daemon. When the item changed in the meantime, the command answers
//! `conflict` and keeps the file: `--from <file>` applies it again without the editor.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use nazarick_app::api::{Api, Auth};
use nazarick_app::dto::{
    GetItemRequest, GetItemResponse, ItemAtVersionRequest, ItemFormat, UpdateItemRequest,
};
use nazarick_app::editing::{self, EditPlan};
use nazarick_core::config::Config;
use nazarick_core::error::{Error, ErrorCode, Result};
use nazarick_core::schema::Schema;
use serde_json::json;

use crate::commands::items::parse_kind;
use crate::output::{print_json, print_text};

/// The message when the editor is empty.
pub const EMPTY_EDITOR: &str =
    "EDITOR is empty. Set it, for example: export EDITOR=vim, or use --editor <command>.";

/// The message when the file gives no operation.
pub const NOTHING_TO_DO: &str = "Nothing to do.";

/// The options of `edit`, as the parser of the command line reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditArgs {
    /// The id of the item, or its slug.
    pub item: String,
    /// The name of a project, when the item is a slug that is in more than one project.
    pub project: Option<String>,
    /// The command of the editor, or `None` for the environment variable `EDITOR`.
    pub editor: Option<String>,
    /// A file of an edit that exists: the command applies it without the editor.
    pub from: Option<PathBuf>,
}

/// The options of `new`, as the parser of the command line reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewArgs {
    /// The kind of the new item.
    pub kind: String,
    /// The command of the editor, or `None` for the environment variable `EDITOR`.
    pub editor: Option<String>,
}

/// The text of a file of an edit, before the command applies it.
struct Draft {
    /// The path of the file.
    path: PathBuf,
    /// The text of the file.
    text: String,
}

/// The result of the steps 1 to 4: the file to apply, or nothing to do.
enum Opened {
    /// The file did not change.
    Nothing,
    /// The file of the edit.
    Draft(Draft),
}

/// Edits an item in the editor (FR-60).
pub fn edit(
    api: &dyn Api,
    config: &Config,
    out: &mut dyn Write,
    json: bool,
    args: EditArgs,
) -> Result<()> {
    let request = GetItemRequest {
        item: args.item,
        format: ItemFormat::Blocks,
        history: false,
        project: args.project,
    };
    let GetItemResponse::Full(item) = api.get_item(&Auth::Human, request)? else {
        return Err(Error::internal(
            "The format `blocks` gave the format `markdown`.",
        ));
    };
    let name = format!("{}-{}.md", item.id, item.slug);
    let template = editing::render_edit_template(&item);
    let opened = open(
        config,
        &name,
        template,
        args.editor.as_deref(),
        args.from.as_deref(),
    )?;
    let draft = match opened {
        Opened::Nothing => return nothing_to_do(json, out),
        Opened::Draft(draft) => draft,
    };
    let parsed = parse(&draft)?;
    // The file was made from the version `version_of_file`. When the item has another
    // version now (a `--from` after a change), the base of the diff is the item at that
    // version: the changes of the file apply on the points that did not change since, and
    // the other changes stay. When the history cannot give the base, the command answers
    // `conflict`, as a session does.
    let version_of_file = parsed.version;
    let mut base = None;
    if version_of_file != item.version {
        match api.item_at_version(
            &Auth::Human,
            ItemAtVersionRequest {
                item: item.id.to_string(),
                version: version_of_file,
                project: None,
            },
        ) {
            Ok(state) => base = Some(state),
            Err(error) if error.code == ErrorCode::NotFound => {
                return Err(conflict(
                    item.version,
                    &draft.path,
                    item.id,
                    version_of_file,
                ));
            }
            Err(error) => return Err(error),
        }
    }
    let plan = editing::diff_item_file(parsed, item.clone(), base.as_ref());
    print_notes(&plan);
    if plan.is_empty() {
        return nothing_to_do(json, out);
    }
    // The apply expects the version of the read (rule 9 for `--from`): the current version.
    let updated = api.update_item(
        &Auth::Human,
        UpdateItemRequest {
            id: item.id,
            expected_version: item.version,
            ops: plan.ops,
        },
    );
    let updated = match updated {
        Ok(updated) => updated,
        Err(error) if error.code == ErrorCode::Conflict => {
            return Err(conflict(
                error.details["current_version"]
                    .as_i64()
                    .unwrap_or(item.version),
                &draft.path,
                item.id,
                version_of_file,
            ));
        }
        Err(error) => return Err(error),
    };
    remove(&draft.path, config);
    let text = format!(
        "Updated {} {} (version {}).",
        updated.id, updated.slug, updated.version
    );
    print_answer(&updated, text, json, out)
}

/// The error of `conflict` (rule 7): the item changed in the meantime. `version_of_file` is
/// the version of the file of the edit.
fn conflict(
    current_version: i64,
    path: &Path,
    id: nazarick_core::model::ItemId,
    version_of_file: i64,
) -> Error {
    Error::new(
        ErrorCode::Conflict,
        format!(
            "The item changed in the meantime (current version {current_version}). The file is \
             at {}. Run: nazarick-ctl edit {id} --from {}",
            path.display(),
            path.display()
        ),
        json!({
            "current_version": current_version,
            "path": path,
            "version_of_file": version_of_file,
        }),
    )
}

/// Makes an item in the editor (FR-60).
pub fn new(
    api: &dyn Api,
    config: &Config,
    out: &mut dyn Write,
    json: bool,
    args: NewArgs,
) -> Result<()> {
    let kind = parse_kind(&args.kind)?;
    let status = Schema::build(config)?.first_status(kind).clone();
    let template = editing::render_new_template(kind, &status);
    let opened = open(
        config,
        &format!("new-{}.md", kind.as_str()),
        template,
        args.editor.as_deref(),
        None,
    )?;
    let draft = match opened {
        Opened::Nothing => return nothing_to_do(json, out),
        Opened::Draft(draft) => draft,
    };
    let parsed = parse(&draft)?;
    let request = editing::plan_new(parsed, kind)?;
    let item = api.create_item(&Auth::Human, request)?;
    remove(&draft.path, config);
    let text = format!("{} {}", item.id, item.slug);
    print_answer(&item, text, json, out)
}

/// The steps 1 to 4 of `edit` for the file `name` of the directory of the edits.
///
/// With `from`, the command reads that file and runs no editor. Else it writes `template`,
/// runs `--editor` or `$EDITOR`, and reads the file back. When the editor does not change
/// the file, the result is [`Opened::Nothing`].
fn open(
    config: &Config,
    name: &str,
    template: String,
    editor: Option<&str>,
    from: Option<&Path>,
) -> Result<Opened> {
    if let Some(path) = from {
        let text = std::fs::read_to_string(path).map_err(|source| file_error(path, source))?;
        return Ok(Opened::Draft(Draft {
            path: path.to_path_buf(),
            text,
        }));
    }
    let directory = edit_directory(config);
    std::fs::create_dir_all(&directory)
        .map_err(|source| Error::internal(format!("{}: {source}", directory.display())))?;
    let path = directory.join(name);
    std::fs::write(&path, &template).map_err(|source| file_error(&path, source))?;
    let editor = match editor.map(str::trim).filter(|editor| !editor.is_empty()) {
        Some(editor) => editor.to_string(),
        None => std::env::var("EDITOR")
            .ok()
            .filter(|editor| !editor.trim().is_empty())
            .ok_or_else(|| Error::invalid("editor", EMPTY_EDITOR))?,
    };
    run_editor(&editor, &path)?;
    let text = std::fs::read_to_string(&path).map_err(|source| file_error(&path, source))?;
    if text == template {
        return Ok(Opened::Nothing);
    }
    Ok(Opened::Draft(Draft { path, text }))
}

/// The directory of the files of the edits: `<data dir>/edit`.
fn edit_directory(config: &Config) -> PathBuf {
    config.data_dir().join("edit")
}

/// Runs `sh -c '<editor> <path>'`. A status that is not 0 is an error; the file stays.
fn run_editor(editor: &str, path: &Path) -> Result<()> {
    // The path is `$1`: the shell reads it as one word, whatever its characters are.
    let status = Command::new("sh")
        .arg("-c")
        .arg(format!("{editor} \"$1\""))
        .arg("nazarick-ctl")
        .arg(path)
        .status()
        .map_err(|source| Error::internal(format!("The editor does not start: {source}")))?;
    if !status.success() {
        return Err(Error::new(
            ErrorCode::InvalidArgument,
            format!(
                "The editor exited with status {}. The file is at {}.",
                status.code().unwrap_or(-1),
                path.display()
            ),
            json!({ "path": path }),
        ));
    }
    Ok(())
}

/// Parses the file of the edit. An error gives the reason and the line.
fn parse(draft: &Draft) -> Result<editing::ParsedFile> {
    let parsed = editing::parse_edit_file(&draft.text).map_err(|error| {
        let line = match error.line {
            Some(line) => format!("line {line}: "),
            None => String::new(),
        };
        Error::invalid(
            "file",
            format!("{}: {line}{}", draft.path.display(), error.reason),
        )
    })?;
    Ok(parsed)
}

/// Removes the file of the edit after a successful apply. A file outside the directory of
/// the edits stays: the user gave it.
fn remove(path: &Path, config: &Config) {
    if path.starts_with(edit_directory(config)) {
        let _ = std::fs::remove_file(path);
    }
}

/// The error of a file that the command cannot read or write.
fn file_error(path: &Path, source: std::io::Error) -> Error {
    Error::internal(format!("{}: {source}", path.display()))
}

/// Prints `Nothing to do.`
fn nothing_to_do(json: bool, out: &mut dyn Write) -> Result<()> {
    if json {
        print_json(&json!({ "message": NOTHING_TO_DO }), out)
    } else {
        print_text(NOTHING_TO_DO, out)
    }
}

/// Prints the notes of the plan on stderr.
fn print_notes(plan: &EditPlan) {
    for note in &plan.notes {
        eprintln!("note: {note}");
    }
}

/// Prints the answer: the JSON form with `json`, or the text form.
fn print_answer<T: serde::Serialize>(
    value: &T,
    text: String,
    json: bool,
    out: &mut dyn Write,
) -> Result<()> {
    if json {
        print_json(value, out)
    } else {
        print_text(&text, out)
    }
}
