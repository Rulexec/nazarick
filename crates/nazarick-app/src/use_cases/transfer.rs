//! The use cases of the transfer: the admin operations `export` and `import` (phases 5 and
//! 6).

use std::path::PathBuf;

use nazarick_core::config::SourceFormat;
use nazarick_core::error::{Error, Result};
use nazarick_store::repo::identities::HUMAN_ID;
use nazarick_store::snapshot::{SnapshotReason, make_snapshot, prune_snapshots};
use nazarick_transfer::export::{ExportOptions, Manifest, run_export};
use nazarick_transfer::import_full::{
    FORMAT as FULL_FORMAT, ImportOptions, SourceFile, import_full, read_manifest_of, read_source,
};
use nazarick_transfer::import_markdown::{
    FORMAT as MARKDOWN_FORMAT, import_markdown, read_markdown_source,
};
use nazarick_transfer::report::{ExportReport, ImportReport};

use super::UseCases;

impl UseCases {
    /// The admin operation `export` (FR-48): the profile `name` of the config.
    ///
    /// The export writes files outside the store. It runs inside the read closure of the
    /// store: one daemon, thus two exports never run at the same time. An unknown profile
    /// gives `not_found`.
    pub fn export(&self, name: &str, options: ExportOptions) -> Result<ExportReport> {
        let current = self.current();
        let profile = current
            .config
            .exports
            .iter()
            .find(|profile| profile.name == name)
            .ok_or_else(|| Error::not_found("export profile", name))?;
        self.store
            .read(|conn| run_export(conn, profile, &options, &self.now()))
    }

    /// The admin operation `import` (FR-42, FR-43, FR-45, FR-46). The format of the source
    /// `name` in the config selects the import: `nazarick-full` or `markdown`. The report
    /// has the name of the format.
    ///
    /// The run reads the files of the source outside the store. When the run is not a dry
    /// run, it makes a snapshot BEFORE the transaction, then it prunes the snapshots. A
    /// failure of the snapshot gives `internal`: no file is imported. Each import writes its
    /// own rows in `transactions` and in `history`, thus the transaction has no history log
    /// of the store.
    ///
    /// A file of a `markdown` source can be `missing`: its item stays, and the file is gone.
    /// `missing` is not a failure.
    pub fn import(&self, name: &str, options: ImportOptions) -> Result<ImportReport> {
        // The config and the schema of the start of the run: the rules of the source.
        let rules = self.current();
        let source = rules
            .config
            .source(name)
            .ok_or_else(|| Error::not_found("source", name))?;
        let format = match source.format {
            SourceFormat::NazarickFull => FULL_FORMAT,
            SourceFormat::Markdown => MARKDOWN_FORMAT,
        };

        // 1. The files, outside the store.
        let files = match source.format {
            SourceFormat::NazarickFull => Files::Full {
                files: read_source(&source.path, Some(&source.glob), &source.exclude)?,
                manifest: read_manifest_of(&source.path)?,
            },
            SourceFormat::Markdown => {
                Files::Markdown(read_markdown_source(&rules.schema, &rules.config, source)?)
            }
        };

        // 2. The snapshot, before the transaction.
        let mut snapshot: Option<PathBuf> = None;
        if !options.dry_run {
            let dir = rules.config.snapshot_dir();
            let path = self
                .store
                .read(|conn| make_snapshot(conn, dir, SnapshotReason::Import))
                .map_err(|error| {
                    Error::internal(format!(
                        "The import cannot make the snapshot: {}",
                        error.message
                    ))
                })?;
            prune_snapshots(dir, rules.config.snapshot_keep())
                .map_err(|error| Error::internal(error.message))?;
            snapshot = Some(path);
            // The import is a write of the day: its snapshot is the one of the day.
            if let Some(manager) = &self.snapshots {
                manager.note_snapshot_of_today(self.clock.as_ref());
            }
        }

        // 3. The transaction: the import makes its own rows in `transactions` and `history`.
        // The config in effect at the write is read inside the transaction: a reload of the
        // config can run while the import reads its files.
        let now = self.now();
        let options_ref = &options;
        let report_files = self.store.transaction(|tx| {
            let current = self.current();
            match &files {
                Files::Full { files, manifest } => import_full(
                    tx,
                    &current.schema,
                    files,
                    manifest.as_ref(),
                    options_ref,
                    &now,
                    HUMAN_ID,
                ),
                Files::Markdown(files) => import_markdown(
                    tx,
                    &current.schema,
                    &current.config,
                    source,
                    files,
                    options_ref,
                    &now,
                    HUMAN_ID,
                ),
            }
        })?;

        // 4. The report.
        let mut report = ImportReport::new(name, options.dry_run, report_files);
        report.format = format.to_string();
        report.snapshot = snapshot;
        Ok(report)
    }
}

/// The files of the source of an import, by format.
enum Files {
    /// The files and the manifest of a source `nazarick-full`.
    Full {
        /// The files that agree with `glob`, without `exclude`.
        files: Vec<SourceFile>,
        /// The manifest of the directory of the source, when it has one.
        manifest: Option<Manifest>,
    },
    /// The files of a source `markdown`.
    Markdown(Vec<nazarick_transfer::import_markdown::MarkdownFile>),
}
