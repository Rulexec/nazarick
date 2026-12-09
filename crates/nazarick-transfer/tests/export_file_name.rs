//! The test of the name of a file of the export: two items must not have the same file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use nazarick_core::config::{ExportFilter, ExportProfile, Flavor};
use nazarick_core::error::{ErrorCode, Result};
use nazarick_core::model::{BlockId, BlockKind, Gap, ItemId, Kind, Origin, Status};
use nazarick_store::repo::items;
use nazarick_store::store::Store;
use nazarick_transfer::export::{ExportOptions, run_export};
use nazarick_transfer::report::ExportReport;

const NOW: &str = "2026-11-28T10:00:00.000Z";

/// Makes an item of the kind `task` with the slug `slug` and one block.
fn make_item(store: &Store, slug: &str) -> ItemId {
    store
        .write(1, |tx, _| {
            let item = items::insert(
                tx,
                items::NewItem {
                    kind: Kind::Task,
                    slug: slug.to_string(),
                    title: format!("Title {slug}"),
                    project: None,
                    status: Status("Initial".to_string()),
                    fields: serde_json::Map::new(),
                    source: None,
                    now: NOW.to_string(),
                },
            )?;
            nazarick_store::repo::blocks::insert(
                tx,
                nazarick_store::repo::blocks::NewBlock {
                    id: BlockId(format!("a{:06}", item.id.0)),
                    item_id: item.id,
                    position: 0,
                    kind: BlockKind::Paragraph,
                    gap_before: Gap::Blank,
                    markdown: "One paragraph.".to_string(),
                    gate_id: None,
                    origin: Origin::Human,
                    now: NOW.to_string(),
                },
            )?;
            Ok(item.id)
        })
        .unwrap()
}

/// A profile with the file name `file_name`, in the directory `to`.
fn profile(to: &Path, file_name: &str) -> ExportProfile {
    ExportProfile {
        name: "main".to_string(),
        flavor: Flavor::Obsidian,
        to: to.to_path_buf(),
        where_: ExportFilter::default(),
        layout: BTreeMap::new(),
        file_name: file_name.to_string(),
    }
}

fn export(store: &Store, profile: &ExportProfile) -> Result<ExportReport> {
    store.read(|conn| run_export(conn, profile, &ExportOptions::default(), NOW))
}

#[test]
fn two_items_with_the_same_file_give_an_error_and_no_write() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    make_item(&store, "one");
    make_item(&store, "two");
    let to: PathBuf = dir.path().join("export");
    std::fs::create_dir_all(&to).unwrap();

    // The default file name has the id of the item: no collision.
    let report = export(&store, &profile(&to, "{id}-{slug}.md")).expect("no collision");
    assert_eq!(report.written.len(), 2);
    std::fs::remove_dir_all(to.join("task")).unwrap();

    // The name of a file without the id: a collision.
    let error = export(&store, &profile(&to, "{kind}.md")).expect_err("the files collide");
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details["field"], "file_name", "{}", error.details);
    assert!(
        error
            .message
            .contains("2 items have the same file: task/task.md"),
        "{}",
        error.message
    );
    // The second export wrote nothing.
    assert!(!to.join("task").exists());
}
