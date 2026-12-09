//! The reports of the transfer: the report of an export (the JSON of the admin operation
//! `export`) and the report of an import.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// One file of the export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileEntry {
    /// The id of the item of the file.
    pub id: i64,
    /// The path of the file, relative to the directory of the export.
    pub path: PathBuf,
}

/// An item that the export left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkippedItem {
    /// The id of the item.
    pub id: i64,
    /// The reason: `no_common_block`.
    pub reason: String,
}

/// The report of an export (FR-48, FR-49). The paths are relative to `to`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportReport {
    /// The name of the profile.
    pub profile: String,
    /// The flavor of the files: `obsidian` or `plain`.
    pub flavor: String,
    /// The directory of the export.
    pub to: PathBuf,
    /// `true` when the run wrote nothing.
    pub dry_run: bool,
    /// The files that the run wrote, by id of the item.
    pub written: Vec<FileEntry>,
    /// The files that had the same content, by id of the item.
    pub unchanged: Vec<FileEntry>,
    /// The files that the prune deleted.
    pub pruned: Vec<PathBuf>,
    /// The items of the selection that have no file, by id of the item.
    pub skipped_items: Vec<SkippedItem>,
    /// The number of the items of the files.
    pub items: usize,
    /// The number of the blocks of these items.
    pub blocks: usize,
}

/// The result of one file of an import (FR-43, FR-46).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileResult {
    /// The file made a new item.
    Created,
    /// The file replaced an item that exists.
    Updated,
    /// The item that exists is equal to the file. Nothing changed.
    Unchanged,
    /// The item of the file is archived.
    Archived,
    /// The import left the item as it is. `reason` says why.
    Skipped,
    /// The file is not valid, or the schema does not accept it. `reason` says why.
    Failed,
    /// The file of an item of a `markdown` source is gone, and the source does not archive
    /// the items of the files that are gone. The item stays as it is.
    Missing,
}

/// The result of one file of an import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportFile {
    /// The path of the file, relative to the path of the source.
    pub path: PathBuf,
    /// The result of the file.
    pub result: FileResult,
    /// The id of the item of the file, when the file gives one.
    pub id: Option<i64>,
    /// The reason of `skipped` and of `failed`.
    pub reason: Option<String>,
    /// The warnings of the file.
    pub warnings: Vec<String>,
    /// The notes of the parse of a file of a `markdown` source.
    #[serde(default)]
    pub notes: Vec<crate::markdown::Note>,
    /// The links of a file that name no file of a source, and that gave no relation.
    #[serde(default)]
    pub unresolved_links: Vec<UnresolvedLink>,
}

/// A link of a file of a `markdown` source that gave no relation (FR-45): its target is
/// no file of the run and no key of a source with `key: path`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnresolvedLink {
    /// The id of the item of the file. `0` in a dry run for an item that does not exist
    /// yet.
    pub item: i64,
    /// The target of the link, as a normalized path below the path of the source.
    pub target: String,
}

impl ReportFile {
    /// A file with the result `result`, no id, no reason, no warning, no note and no
    /// unresolved link.
    pub fn new(path: impl Into<PathBuf>, result: FileResult) -> ReportFile {
        ReportFile {
            path: path.into(),
            result,
            id: None,
            reason: None,
            warnings: Vec::new(),
            notes: Vec::new(),
            unresolved_links: Vec::new(),
        }
    }
}

/// The number of the files of an import by result.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportCounts {
    /// The number of the files that made an item.
    pub created: usize,
    /// The number of the files that replaced an item.
    pub updated: usize,
    /// The number of the files equal to their item.
    pub unchanged: usize,
    /// The number of the files that archived an item.
    pub archived: usize,
    /// The number of the files that the import skipped.
    pub skipped: usize,
    /// The number of the files that failed.
    pub failed: usize,
}

impl ImportCounts {
    /// The counts of the results of `files`.
    pub fn of(files: &[ReportFile]) -> ImportCounts {
        let mut counts = ImportCounts::default();
        for file in files {
            match file.result {
                FileResult::Created => counts.created += 1,
                FileResult::Updated => counts.updated += 1,
                FileResult::Unchanged => counts.unchanged += 1,
                FileResult::Archived => counts.archived += 1,
                FileResult::Skipped => counts.skipped += 1,
                // A file that is gone has no count.
                FileResult::Missing => {}
                FileResult::Failed => counts.failed += 1,
            }
        }
        counts
    }
}

/// The report of an import of `nazarick-full` (FR-43, FR-46). `snapshot` is the path of the
/// snapshot that the use case made before the transaction: it is `None` here, and the use
/// case sets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportReport {
    /// The path of the source.
    pub source: String,
    /// The name of the format: `nazarick-full`.
    pub format: String,
    /// `true` when the run changed nothing.
    pub dry_run: bool,
    /// The result of each file, in the order of the paths.
    pub files: Vec<ReportFile>,
    /// The number of the files by result.
    pub counts: ImportCounts,
    /// The path of the snapshot of the run, when it made one.
    pub snapshot: Option<PathBuf>,
}

impl ImportReport {
    /// The report of the files `files` of an import, with no snapshot.
    pub fn new(source: impl Into<String>, dry_run: bool, files: Vec<ReportFile>) -> ImportReport {
        let counts = ImportCounts::of(&files);
        ImportReport {
            source: source.into(),
            format: crate::import_full::FORMAT.to_string(),
            dry_run,
            files,
            counts,
            snapshot: None,
        }
    }

    /// `true` when at least one file is `failed`: the exit code of the CLI is 1.
    pub fn has_failures(&self) -> bool {
        self.counts.failed > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_counts_follow_the_results_and_the_failures_give_the_exit_code() {
        let files = vec![
            ReportFile {
                path: PathBuf::from("a.md"),
                result: FileResult::Created,
                id: Some(1),
                reason: None,
                warnings: Vec::new(),
                notes: Vec::new(),
                unresolved_links: Vec::new(),
            },
            ReportFile {
                path: PathBuf::from("b.md"),
                result: FileResult::Created,
                id: Some(2),
                reason: None,
                warnings: Vec::new(),
                notes: Vec::new(),
                unresolved_links: Vec::new(),
            },
            ReportFile::new("gone.md", FileResult::Missing),
            ReportFile {
                path: PathBuf::from("c.md"),
                result: FileResult::Failed,
                id: None,
                reason: Some("format_version is 2".to_string()),
                warnings: Vec::new(),
                notes: Vec::new(),
                unresolved_links: Vec::new(),
            },
        ];
        let report = ImportReport::new("src", false, files);
        assert_eq!(
            report.counts,
            ImportCounts {
                created: 2,
                failed: 1,
                ..ImportCounts::default()
            }
        );
        assert!(report.has_failures());
        assert_eq!(report.format, "nazarick-full");
        assert_eq!(report.snapshot, None);
        assert!(!ImportReport::new("src", true, Vec::new()).has_failures());
    }

    #[test]
    fn the_json_names_are_snake_case() {
        assert_eq!(
            serde_json::to_value(FileResult::Unchanged).unwrap(),
            "unchanged"
        );
        let back: FileResult = serde_json::from_value("failed".into()).unwrap();
        assert_eq!(back, FileResult::Failed);
        assert!(serde_json::from_value::<FileResult>("written".into()).is_err());
    }
}
