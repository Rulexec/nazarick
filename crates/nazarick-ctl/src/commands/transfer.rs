//! The commands `export` and `import`: the admin operations of the transfer.

use std::io::Write;

use nazarick_app::api::Api;
use nazarick_app::dto::{ExportInput, ExportReport, FileResult, ImportInput, ImportReport};
use nazarick_core::error::Result;

use crate::commands::print_answer;

/// The indentation of the line of a warning.
const INDENT: &str = "  ";

/// The options of `export`, as the parser of the command line reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportArgs {
    /// The name of the profile in `exports` of the config.
    pub profile: String,
    /// The blocks with a gate stay in the files.
    pub include_phantom: bool,
    /// The files of the previous manifest that this run does not keep are deleted.
    pub prune: bool,
    /// The run writes nothing.
    pub dry_run: bool,
}

/// The options of `import`, as the parser of the command line reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportArgs {
    /// The name of the source in `sources` of the config.
    pub source: String,
    /// The run changes nothing.
    pub dry_run: bool,
    /// An item that exists is replaced whole by its file.
    pub replace: bool,
}

/// Exports the items with the profile `profile`, prints the report, and gives the report:
/// the caller gives the exit code when the report asks for it.
///
/// The export is an admin operation: the credential is always the human identity, so the
/// method `export` of the API takes no credential.
pub fn export(
    api: &dyn Api,
    out: &mut dyn Write,
    json: bool,
    arguments: ExportArgs,
) -> Result<ExportReport> {
    let request = ExportInput {
        profile: arguments.profile,
        include_phantom: arguments.include_phantom,
        prune: arguments.prune,
        dry_run: arguments.dry_run,
    };
    let report = api.export(request)?;
    print_answer(&report, export_text, json, out)?;
    Ok(report)
}

/// Imports the files of the source `source`. The result is the report: the caller gives the
/// exit code 1 when it has failures (see [`ImportReport::has_failures`]).
///
/// The import is an admin operation: the credential is always the human identity, so the
/// method `import` of the API takes no credential.
/// Imports the files of the source `source`, prints the report, and gives the report: the
/// caller gives the exit code 1 when it has failures (see [`ImportReport::has_failures`]).
///
/// The import is an admin operation: the credential is always the human identity, so the
/// method `import` of the API takes no credential.
pub fn import(
    api: &dyn Api,
    out: &mut dyn Write,
    json: bool,
    arguments: ImportArgs,
) -> Result<ImportReport> {
    let request = ImportInput {
        source: arguments.source,
        dry_run: arguments.dry_run,
        replace: arguments.replace,
    };
    let report = api.import(request)?;
    print_answer(&report, import_text, json, out)?;
    Ok(report)
}

/// The text form of the report of an export: one line for each file of `written`, of
/// `unchanged`, of `pruned` and of `skipped_items`, then the counts. With a dry run, the
/// first line is `dry run`. The paths are relative to the directory of the export.
pub fn export_text(report: &ExportReport) -> String {
    let mut lines: Vec<String> = Vec::new();
    if report.dry_run {
        lines.push("dry run".to_string());
    }
    for entry in &report.written {
        lines.push(format!("written {} {}", entry.id, entry.path.display()));
    }
    for entry in &report.unchanged {
        lines.push(format!("unchanged {} {}", entry.id, entry.path.display()));
    }
    for path in &report.pruned {
        lines.push(format!("pruned {}", path.display()));
    }
    for item in &report.skipped_items {
        lines.push(format!("skipped {} {}", item.id, item.reason));
    }
    lines.push(format!(
        "written {}, unchanged {}, pruned {}, skipped items {}",
        report.written.len(),
        report.unchanged.len(),
        report.pruned.len(),
        report.skipped_items.len()
    ));
    lines.join("\n")
}

/// The text form of the report of an import: one line for each file (`<result> <path>` and
/// its reason), then below the line of the file one line for each warning, one line for each
/// note of the parse (`note: <code> <detail>`) and one line for each unresolved link
/// (`unresolved: <target>`), then the counts.
pub fn import_text(report: &ImportReport) -> String {
    let mut lines: Vec<String> = Vec::new();
    if report.dry_run {
        lines.push("dry run".to_string());
    }
    for file in &report.files {
        let mut line = format!("{} {}", result_text(file.result), file.path.display());
        if let Some(reason) = &file.reason {
            line.push_str(&format!(" ({reason})"));
        }
        lines.push(line);
        for warning in &file.warnings {
            lines.push(format!("{INDENT}warning: {warning}"));
        }
        for note in &file.notes {
            lines.push(format!("{INDENT}note: {} {}", note.code, note.detail));
        }
        for link in &file.unresolved_links {
            lines.push(format!("{INDENT}unresolved: {}", link.target));
        }
    }
    let counts = &report.counts;
    lines.push(format!(
        "created {}, updated {}, unchanged {}, archived {}, skipped {}, failed {}",
        counts.created,
        counts.updated,
        counts.unchanged,
        counts.archived,
        counts.skipped,
        counts.failed
    ));
    lines.join("\n")
}

/// The name of the result of a file of an import, as the text form prints it.
fn result_text(result: FileResult) -> &'static str {
    match result {
        FileResult::Created => "created",
        FileResult::Updated => "updated",
        FileResult::Unchanged => "unchanged",
        FileResult::Archived => "archived",
        FileResult::Skipped => "skipped",
        FileResult::Missing => "missing",
        FileResult::Failed => "failed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_app::dto::{FileEntry, ReportFile};
    use std::path::PathBuf;

    /// A file of an export.
    fn entry(id: i64, path: &str) -> FileEntry {
        FileEntry {
            id,
            path: PathBuf::from(path),
        }
    }

    /// A report of an export with the given files.
    fn report(dry_run: bool, written: Vec<FileEntry>, unchanged: Vec<FileEntry>) -> ExportReport {
        ExportReport {
            profile: "demo".to_string(),
            flavor: "obsidian".to_string(),
            to: PathBuf::from("/tmp/export"),
            dry_run,
            written,
            unchanged,
            pruned: Vec::new(),
            skipped_items: Vec::new(),
            items: 0,
            blocks: 0,
        }
    }

    /// A file of an import.
    fn file(path: &str, result: FileResult, reason: Option<&str>) -> ReportFile {
        ReportFile {
            path: PathBuf::from(path),
            result,
            id: Some(1),
            reason: reason.map(str::to_string),
            warnings: Vec::new(),
            notes: Vec::new(),
            unresolved_links: Vec::new(),
        }
    }

    #[test]
    fn export_text_gives_each_file_then_the_counts() {
        let mut report = report(false, vec![entry(1, "task/1-first.md")], Vec::new());
        report.unchanged.push(entry(2, "task/2-second.md"));
        report.pruned.push(PathBuf::from("task/3-old.md"));
        report.skipped_items.push(nazarick_app::dto::SkippedItem {
            id: 4,
            reason: "no_common_block".to_string(),
        });
        assert_eq!(
            export_text(&report),
            [
                "written 1 task/1-first.md",
                "unchanged 2 task/2-second.md",
                "pruned task/3-old.md",
                "skipped 4 no_common_block",
                "written 1, unchanged 1, pruned 1, skipped items 1",
            ]
            .join("\n")
        );
    }

    #[test]
    fn export_text_starts_with_dry_run() {
        let report = report(true, Vec::new(), Vec::new());
        assert_eq!(
            export_text(&report),
            "dry run\nwritten 0, unchanged 0, pruned 0, skipped items 0"
        );
    }

    #[test]
    fn import_text_gives_each_file_its_warnings_then_the_counts() {
        let mut report = ImportReport::new(
            "src",
            false,
            vec![
                file("a.md", FileResult::Created, None),
                file("b.md", FileResult::Skipped, Some("exists")),
                file(
                    "bad.md",
                    FileResult::Failed,
                    Some("line 1: format_version is 2"),
                ),
            ],
        );
        report.files[0]
            .warnings
            .push("a block has no id".to_string());
        assert_eq!(
            import_text(&report),
            [
                "created a.md",
                "  warning: a block has no id",
                "skipped b.md (exists)",
                "failed bad.md (line 1: format_version is 2)",
                "created 1, updated 0, unchanged 0, archived 0, skipped 1, failed 1",
            ]
            .join("\n")
        );
    }

    #[test]
    fn import_text_gives_the_notes_and_the_unresolved_links_below_the_line_of_the_file() {
        let file: ReportFile = serde_json::from_value(serde_json::json!({
            "path": "a.md",
            "result": "created",
            "id": 1,
            "reason": null,
            "warnings": [],
            "notes": [
                { "code": "field_missing", "detail": "owner" },
                { "code": "unknown_status", "detail": "Later" }
            ],
            "unresolved_links": [{ "item": 1, "target": "plans/nowhere.md" }]
        }))
        .unwrap();
        let report = ImportReport::new("src", false, vec![file]);
        assert_eq!(
            import_text(&report),
            [
                "created a.md",
                "  note: field_missing owner",
                "  note: unknown_status Later",
                "  unresolved: plans/nowhere.md",
                "created 1, updated 0, unchanged 0, archived 0, skipped 0, failed 0",
            ]
            .join("\n")
        );
    }

    #[test]
    fn import_text_starts_with_dry_run() {
        let report = ImportReport::new("src", true, Vec::new());
        assert_eq!(
            import_text(&report),
            "dry run\ncreated 0, updated 0, unchanged 0, archived 0, skipped 0, failed 0"
        );
    }
}
