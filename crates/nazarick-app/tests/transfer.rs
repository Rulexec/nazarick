//! The integration tests of the use cases `export` and `import` (step 5b-1). Each test writes
//! only in a directory of `tempfile::tempdir`.

mod common;

use std::path::Path;
use std::sync::Arc;

use common::{App, MockClock, config, open};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{
    CreateItemRequest, GraphRequest, ListItemsRequest, RelationInput, Sort, StatusFilter,
};
use nazarick_app::use_cases::UseCases;
use nazarick_core::config::{
    Config, ExportFilter, ExportProfile, Flavor, SourceConfig, SourceFormat,
};
use nazarick_core::error::ErrorCode;
use nazarick_core::model::{Kind, RelationType};
use nazarick_store::error_map::SqlResultExt;
use nazarick_store::snapshot::list_snapshots;
use nazarick_transfer::export::ExportOptions;
use nazarick_transfer::import_full::ImportOptions;

/// The name of the export profile of the tests.
const PROFILE: &str = "pages";

/// The name of the source of the tests.
const SOURCE: &str = "backup";

/// A config with the export profile `pages` in `root/export` and the source `backup` on the
/// same directory. The format of the source is `format`. The snapshots are in `root/data`.
fn transfer_config(root: &Path, format: SourceFormat) -> Config {
    let out = root.join("export");
    Config {
        exports: vec![ExportProfile {
            name: PROFILE.to_string(),
            flavor: Flavor::Obsidian,
            to: out.clone(),
            where_: ExportFilter::default(),
            layout: Default::default(),
            file_name: "{id}-{slug}.md".to_string(),
        }],
        sources: vec![SourceConfig {
            name: SOURCE.to_string(),
            format,
            path: out,
            glob: "**/*.md".to_string(),
            exclude: Vec::new(),
            markdown: None,
        }],
        ..config()
    }
    .with_data_dir(root.join("data"))
}

/// A request of `create_item` for a page of the kind `memory`.
fn page(slug: &str, markdown: &str, relations: Option<Vec<RelationInput>>) -> CreateItemRequest {
    CreateItemRequest {
        kind: Kind::Memory,
        title: slug.to_string(),
        project: None,
        status: None,
        slug: Some(slug.to_string()),
        tags: None,
        fields: None,
        markdown: Some(markdown.to_string()),
        relations,
        gate: None,
    }
}

/// Makes two items with one relation between them: `see-also` from `one` to `two`.
fn two_items(app: &App) {
    let relation = RelationInput {
        type_: RelationType("see-also".to_string()),
        to: "two".to_string(),
    };
    app.use_cases
        .create_item(&Caller::HUMAN, page("two", "The second page.", None))
        .unwrap();
    app.use_cases
        .create_item(
            &Caller::HUMAN,
            page("one", "The first page.", Some(vec![relation])),
        )
        .unwrap();
}

/// The number of rows of `transactions`, and the number of these rows that have no entry
/// in `history`.
fn transaction_counts(cases: &UseCases) -> (i64, i64) {
    cases
        .store
        .read(|conn| {
            let total: i64 = conn
                .query_row("SELECT COUNT(*) FROM transactions", [], |row| row.get(0))
                .internal()?;
            let empty: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM transactions t
                 WHERE NOT EXISTS (SELECT 1 FROM history h WHERE h.seq = t.seq)",
                    [],
                    |row| row.get(0),
                )
                .internal()?;
            Ok((total, empty))
        })
        .unwrap()
}

/// The request of the list of the items of the kind `memory`.
fn memories() -> ListItemsRequest {
    ListItemsRequest {
        kind: Kind::Memory,
        project: None,
        status: StatusFilter::default(),
        tags: None,
        related_to: None,
        limit: None,
        min_tokens: None,
        sort: Sort::default(),
    }
}

/// The use cases on a new empty database in `root`, with the source `backup` on `root/export`.
fn importer(root: &Path) -> UseCases {
    UseCases::open(
        &root.join("other/nazarick.db"),
        "ada",
        None,
        transfer_config(root, SourceFormat::NazarickFull),
        Arc::new(MockClock::at(common::T0)),
    )
    .unwrap()
}

#[test]
fn an_unknown_profile_or_source_gives_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let app = open(transfer_config(dir.path(), SourceFormat::NazarickFull));

    let error = app
        .use_cases
        .export("nope", ExportOptions::default())
        .expect_err("an unknown profile");
    assert_eq!(error.code, ErrorCode::NotFound);

    let error = app
        .use_cases
        .import("nope", ImportOptions::default())
        .expect_err("an unknown source");
    assert_eq!(error.code, ErrorCode::NotFound);
}

#[test]
fn a_source_of_the_markdown_format_imports_its_files_as_items() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = transfer_config(dir.path(), SourceFormat::Markdown);
    config.sources[0].markdown = Some(nazarick_core::config::MarkdownSource {
        kind: Kind::Memory,
        key: Default::default(),
        title: nazarick_core::config::TitleRule::FirstH1,
        project: nazarick_core::config::ProjectRule::None,
        status: nazarick_core::config::StatusRule::Default,
        fields: Default::default(),
        links: Default::default(),
        archive_missing: false,
    });
    let out = dir.path().join("export");
    std::fs::create_dir(&out).unwrap();
    std::fs::write(out.join("one.md"), "# One\n\nThe first page.\n").unwrap();
    std::fs::write(out.join("two.md"), "# Two\n\nThe second page.\n").unwrap();
    let app = open(config);

    let before = transaction_counts(&app.use_cases);
    let report = app
        .use_cases
        .import(SOURCE, ImportOptions::default())
        .expect("the import");
    assert_eq!(report.format, "markdown");
    assert_eq!(report.source, SOURCE);
    assert_eq!(report.counts.created, 2);
    assert_eq!(report.counts.failed, 0);
    assert!(!report.has_failures());
    let items = app
        .use_cases
        .list_items(&Caller::HUMAN, memories())
        .unwrap()
        .items;
    assert_eq!(items.len(), 2);

    // Each new row of `transactions` has its entries in `history`.
    let after = transaction_counts(&app.use_cases);
    assert_eq!(after.0 - before.0, 2);
    assert_eq!(after.1, 0);
}

#[test]
fn an_export_then_an_import_into_an_empty_store_gives_the_items_back() {
    let dir = tempfile::tempdir().unwrap();
    let app = open(transfer_config(dir.path(), SourceFormat::NazarickFull));
    two_items(&app);

    let report = app
        .use_cases
        .export(PROFILE, ExportOptions::default())
        .expect("the export");
    assert_eq!(report.profile, PROFILE);
    assert_eq!(report.written.len(), 2, "{}", report.written.len());
    assert_eq!(report.items, 2);
    assert!(report.blocks >= 2);
    assert!(report.skipped_items.is_empty());

    // The count of the tokens of each item, before the import.
    let counts = |cases: &UseCases| -> Vec<(String, i64)> {
        let mut rows: Vec<(String, i64)> = cases
            .list_items(&Caller::Human, memories())
            .unwrap()
            .items
            .into_iter()
            .map(|row| (row.slug, row.token_count))
            .collect();
        rows.sort();
        rows
    };
    let before_counts = counts(&app.use_cases);
    assert!(
        before_counts.len() == 2 && before_counts.iter().all(|(_, count)| *count > 0),
        "each page has tokens: {before_counts:?}"
    );

    let other = importer(dir.path());
    let before = transaction_counts(&other);
    let report = other
        .import(SOURCE, ImportOptions::default())
        .expect("the import");
    assert_eq!(report.counts.created, 2, "{}", report.counts.created);
    assert_eq!(report.format, "nazarick-full");
    // The items have the count of their pages after the import.
    assert_eq!(counts(&other), before_counts);

    // The items are back, with the relation between them.
    let items = other.list_items(&Caller::HUMAN, memories()).unwrap().items;
    assert_eq!(items.len(), 2);
    let first = items
        .iter()
        .find(|row| row.slug == "one")
        .expect("the item one");
    let graph = other
        .graph(
            &Caller::HUMAN,
            GraphRequest {
                item: first.id.to_string(),
                depth: Some(1),
                project: None,
            },
        )
        .unwrap();
    assert_eq!(graph.edges.len(), 1, "{}", graph.edges.len());

    // Each new row of `transactions` has its entries in `history`.
    let after = transaction_counts(&other);
    assert_eq!(after.0 - before.0, 2);
    assert_eq!(after.1, 0);
}

#[test]
fn an_import_that_is_not_a_dry_run_makes_a_snapshot_and_the_report_has_its_path() {
    let dir = tempfile::tempdir().unwrap();
    let app = open(transfer_config(dir.path(), SourceFormat::NazarickFull));
    two_items(&app);
    app.use_cases
        .export(PROFILE, ExportOptions::default())
        .unwrap();

    let other = importer(dir.path());
    let report = other
        .import(SOURCE, ImportOptions::default())
        .expect("the import");
    let path = report.snapshot.clone().expect("the snapshot of the import");
    assert!(path.is_file(), "{}", path.display());

    let dir = other.current().config.snapshot_dir().to_path_buf();
    let snapshots = list_snapshots(&dir).unwrap();
    // The writes of the items of the test made the daily snapshot before the import.
    assert_eq!(
        snapshots
            .iter()
            .map(|s| s.reason.as_str())
            .collect::<Vec<_>>(),
        ["import", "daily"]
    );
    assert_eq!(snapshots[0].path, path);
}

#[test]
fn an_import_with_dry_run_makes_no_snapshot_and_no_item() {
    let dir = tempfile::tempdir().unwrap();
    let app = open(transfer_config(dir.path(), SourceFormat::NazarickFull));
    two_items(&app);
    app.use_cases
        .export(PROFILE, ExportOptions::default())
        .unwrap();

    let other = importer(dir.path());
    let report = other
        .import(
            SOURCE,
            ImportOptions {
                dry_run: true,
                ..ImportOptions::default()
            },
        )
        .expect("the import");
    assert!(report.dry_run);
    assert_eq!(report.snapshot, None);
    assert_eq!(report.counts.created, 2, "the dry run computes the result");
    // No snapshot of the import. (The writes of the items of the test made the daily
    // snapshot before.)
    assert!(
        list_snapshots(other.current().config.snapshot_dir())
            .unwrap()
            .iter()
            .all(|snapshot| snapshot.reason != "import")
    );
    assert!(
        other
            .list_items(&Caller::HUMAN, memories())
            .unwrap()
            .items
            .is_empty()
    );
}

#[cfg(unix)]
#[test]
fn an_import_whose_snapshot_fails_gives_internal_and_changes_nothing() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let app = open(transfer_config(dir.path(), SourceFormat::NazarickFull));
    two_items(&app);
    app.use_cases
        .export(PROFILE, ExportOptions::default())
        .unwrap();

    // The directory of the snapshots is below a directory with the mode `0500`.
    let locked = dir.path().join("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
    // Skip the test when the user can write in the directory (the user is root).
    if std::fs::File::create(locked.join("probe")).is_ok() {
        return;
    }
    let mut config = transfer_config(dir.path(), SourceFormat::NazarickFull);
    config.snapshots.dir = locked.join("snapshots");
    let other = UseCases::open(
        &dir.path().join("other/nazarick.db"),
        "ada",
        None,
        config,
        Arc::new(MockClock::at(common::T0)),
    )
    .unwrap();

    let error = other
        .import(SOURCE, ImportOptions::default())
        .expect_err("the snapshot fails");
    assert_eq!(error.code, ErrorCode::Internal);
    assert!(error.message.contains("snapshot"), "{}", error.message);
    assert!(
        other
            .list_items(&Caller::HUMAN, memories())
            .unwrap()
            .items
            .is_empty()
    );
    assert_eq!(transaction_counts(&other), (0, 0));
}

#[test]
fn the_import_gives_the_status_of_each_file() {
    let dir = tempfile::tempdir().unwrap();
    let app = open(transfer_config(dir.path(), SourceFormat::NazarickFull));
    app.use_cases
        .create_item(
            &Caller::HUMAN,
            page("solo", "One paragraph.\n\nAnother paragraph.", None),
        )
        .unwrap();
    app.use_cases
        .export(PROFILE, ExportOptions::default())
        .unwrap();

    let other = importer(dir.path());
    let report = other
        .import(SOURCE, ImportOptions::default())
        .expect("the import");
    assert_eq!(report.files.len(), 1);
    assert_eq!(report.counts.failed, 0, "{:?}", report.files[0].reason);
    let again = other
        .import(SOURCE, ImportOptions::default())
        .expect("the second import");
    assert_eq!(again.counts.created, 0, "the item exists");
}
