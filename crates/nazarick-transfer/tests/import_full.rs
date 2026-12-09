//! The tests of the import of `nazarick-full` (phase 5a-4). Each test uses a store and a
//! directory of source in a directory of `tempfile::tempdir`.

mod common;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use nazarick_core::config::{Config, ExportFilter, ExportProfile, Flavor as ProfileFlavor};
use nazarick_core::model::{Block, BlockId, BlockKind, Gap, GateState, ItemId, Kind, Origin};
use nazarick_core::schema::Schema;
use nazarick_store::error_map::SqlResultExt;
use nazarick_store::repo::{blocks, gates, history, items, relations};
use nazarick_store::rusqlite::Connection;
use nazarick_store::store::Store;
use nazarick_transfer::export::{ExportOptions, Manifest, run_export};
use nazarick_transfer::full::{Flavor, load_item, render_full};
use nazarick_transfer::import_full::{
    BLOCK_ID_CHANGED, EXISTS, ImportOptions, RELATION_SKIPPED, RELATION_TARGET_UNKNOWN, REPLACED,
    SourceFile, import_full, read_manifest_of, read_source,
};
use nazarick_transfer::report::{FileResult, ImportCounts, ImportReport, ReportFile};

const NOW: &str = "2026-11-28T10:00:00.000Z";

/// A store, the schema, and the directory of the source of a test.
struct Fixture {
    dir: tempfile::TempDir,
    store: Store,
    source: PathBuf,
    schema: Schema,
}

/// Opens a store in a temporary directory. `source` is `source` below it.
fn open() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let source = dir.path().join("source");
    fs::create_dir_all(&source).unwrap();
    Fixture {
        dir,
        store,
        source,
        schema: Schema::build(&Config::default()).unwrap(),
    }
}

/// One block of a file of a test: its id, its Markdown, and the label of its gate.
type FileBlock<'a> = (&'a str, &'a str, Option<&'a str>);

/// The text of a file `nazarick-full` of a task, written by hand.
fn file_text(
    id: i64,
    slug: &str,
    title: &str,
    file_blocks: &[FileBlock<'_>],
    relations_of: &[(&str, i64)],
) -> String {
    let mut text = format!(
        "---\nformat: nazarick-full\nformat_version: 1\nid: {id}\nkind: task\nslug: {slug}\n\
         title: {title}\nstatus: Initial\nproject: null\ntags: [rust]\nversion: 3\n\
         source: work\nfields: {{}}\ncreated_at: 2026-11-01T10:00:00Z\n\
         updated_at: 2026-11-01T11:00:00Z\ndefault_origin: human\nrelations: ["
    );
    let relations: Vec<String> = relations_of
        .iter()
        .map(|(type_, to)| format!("{{type: {type_}, to: {to}}}"))
        .collect();
    text.push_str(&relations.join(", "));
    text.push_str("]\n---\n\n");
    for (id, markdown, gate) in file_blocks {
        text.push_str(markdown);
        text.push_str(&format!("\n<!-- nz:{id} -->\n"));
        if let Some(gate) = gate {
            text.push_str(&format!("<!-- nz {{\"gate\": \"{gate}\"}} -->\n"));
        }
        text.push('\n');
    }
    text
}

/// Writes `text` at `relative` below the directory of the source.
fn write(fx: &Fixture, relative: &str, text: &str) {
    let path = fx.source.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Lists and parses the files of the source, with no exclusion and the default glob.
fn read(fx: &Fixture) -> Vec<SourceFile> {
    read_source(&fx.source, None, &[]).unwrap()
}

/// Runs the import of `files` inside one write of the store.
fn run(
    fx: &Fixture,
    files: &[SourceFile],
    manifest: Option<&Manifest>,
    options: &ImportOptions,
) -> Vec<ReportFile> {
    fx.store
        .write(1, |tx, _| {
            import_full(tx, &fx.schema, files, manifest, options, NOW, 1)
        })
        .unwrap()
}

/// The options of a run.
fn options(dry_run: bool, replace: bool) -> ImportOptions {
    ImportOptions { dry_run, replace }
}

/// The report of the file at `path`.
fn report_of<'a>(reports: &'a [ReportFile], path: &str) -> &'a ReportFile {
    reports
        .iter()
        .find(|report| report.path == Path::new(path))
        .unwrap_or_else(|| panic!("the report has no file `{path}`"))
}

/// The counts of a report, with `created`, `updated`, `unchanged`, `skipped` and `failed`.
fn counts(report: &ImportReport) -> ImportCounts {
    report.counts.clone()
}

/// The number of the rows of a table.
fn count(fx: &Fixture, table: &str) -> i64 {
    fx.store
        .read(|conn| {
            conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .internal()
        })
        .unwrap()
}

/// The names of the operations of the history of the item `id`, in the order of the entries.
fn operations(fx: &Fixture, id: ItemId) -> Vec<String> {
    let mut names: Vec<String> = fx
        .store
        .read(|conn| history::for_item(conn, id))
        .unwrap()
        .into_iter()
        .map(|row| row.operation)
        .collect();
    names.reverse();
    names
}

/// The blocks of the item `id`.
fn blocks_of(fx: &Fixture, id: ItemId) -> Vec<Block> {
    fx.store.read(|conn| blocks::list(conn, id)).unwrap()
}

/// The item `id` as one file of the format, in the plain flavor. The file parses to an
/// item equal to the item of the store.
fn file_of(fx: &Fixture, id: ItemId) -> String {
    let full = fx.store.read(|conn| load_item(conn, id)).unwrap();
    render_full(&full, Flavor::Plain, &HashMap::new())
}

/// A block of an item of a test of the store: its id, its Markdown, its kind, its gap, the
/// label of its gate, and its origin.
type SeedBlock<'a> = (&'a str, &'a str, BlockKind, Gap, Option<&'a str>, Origin);

/// Makes a task with its blocks and returns its id. The blocks are in the order of the list.
fn seed(fx: &Fixture, slug: &str, title: &str, seeds: &[SeedBlock<'_>]) -> ItemId {
    put(&fx.store, Kind::Task, slug, title, "Initial", &[], seeds)
}

/// Makes an item of the kind `kind` with its blocks and returns its id.
fn put(
    store: &Store,
    kind: Kind,
    slug: &str,
    title: &str,
    status: &str,
    tags: &[&str],
    seeds: &[SeedBlock<'_>],
) -> ItemId {
    store
        .write(1, |tx, _| {
            let item = items::insert(
                tx,
                items::NewItem {
                    kind,
                    slug: slug.to_string(),
                    title: title.to_string(),
                    project: None,
                    status: nazarick_core::model::Status(status.to_string()),
                    fields: serde_json::Map::new(),
                    source: None,
                    now: NOW.to_string(),
                },
            )?;
            let tags: Vec<String> = tags.iter().map(|tag| tag.to_string()).collect();
            items::set_tags(tx, item.id, &tags)?;
            for (position, (id, markdown, block_kind, gap, gate, origin)) in
                seeds.iter().enumerate()
            {
                let gate_id = match gate {
                    Some(label) => Some(gates::get_by_label(tx, label)?.unwrap().id),
                    None => None,
                };
                blocks::insert(
                    tx,
                    blocks::NewBlock {
                        id: BlockId(id.to_string()),
                        item_id: item.id,
                        position: position as i64,
                        kind: *block_kind,
                        gap_before: *gap,
                        markdown: markdown.to_string(),
                        gate_id,
                        origin: origin.clone(),
                        now: NOW.to_string(),
                    },
                )?;
            }
            Ok(item.id)
        })
        .unwrap()
}

/// Makes a gate with the label `label` in the state `state`.
fn make_gate(fx: &Fixture, label: &str, state: GateState) {
    fx.store
        .write(1, |tx, _| gates::insert(tx, label, state, NOW).map(|_| ()))
        .unwrap();
}

/// The names of the blocks of the item `id`, in the order of the page.
fn ids_of(fx: &Fixture, id: ItemId) -> Vec<String> {
    blocks_of(fx, id)
        .into_iter()
        .map(|block| block.id.0)
        .collect()
}

/// Reads a file of the directory `dir`.
fn text_at(dir: &Path, relative: &str) -> String {
    fs::read_to_string(dir.join(relative)).unwrap()
}

/// Runs a read on the connection of the store.
fn read_with<T>(fx: &Fixture, f: impl FnOnce(&Connection) -> nazarick_core::error::Result<T>) -> T {
    fx.store.read(f).unwrap()
}

#[test]
fn read_source_lists_the_files_in_the_order_of_the_paths_without_the_directory_of_nazarick() {
    let fx = open();
    write(&fx, "b.md", "not a file of the format");
    write(&fx, "a.md", "not a file of the format");
    write(&fx, "notes/c.md", "not a file of the format");
    write(&fx, "_nazarick/manifest.json", "{}");
    write(&fx, "x.txt", "text");

    let files = read(&fx);
    let paths: Vec<String> = files
        .iter()
        .map(|file| file.path.to_string_lossy().into_owned())
        .collect();
    assert_eq!(paths, ["a.md", "b.md", "notes/c.md"]);
    // A file that does not parse gives its error, and the function succeeds.
    assert!(files[0].parsed.is_err());

    let files = read_source(&fx.source, Some("notes/*.md"), &[]).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, Path::new("notes/c.md"));

    let files = read_source(&fx.source, None, &["notes/**".to_string()]).unwrap();
    assert_eq!(files.len(), 2);
    assert!(read_source(&fx.source, Some("a["), &[]).is_err());
}

#[test]
fn a_file_with_an_other_version_fails_and_the_other_files_import() {
    let fx = open();
    let bad = file_text(1, "bad", "Bad", &[("a0000001", "Text.", None)], &[])
        .replace("format_version: 1", "format_version: 2");
    write(&fx, "a-bad.md", &bad);
    write(
        &fx,
        "b-good.md",
        &file_text(2, "good", "Good", &[("b0000002", "Text.", None)], &[]),
    );

    let reports = run(&fx, &read(&fx), None, &options(false, false));

    let failed = report_of(&reports, "a-bad.md");
    assert_eq!(failed.result, FileResult::Failed);
    assert_eq!(
        failed.reason.as_deref(),
        Some("line 1: format_version is 2")
    );
    let created = report_of(&reports, "b-good.md");
    assert_eq!(created.result, FileResult::Created);
    assert_eq!(created.id, Some(2));
    assert!(read_with(&fx, |conn| items::get(conn, ItemId(1))).is_none());
    assert!(read_with(&fx, |conn| items::get(conn, ItemId(2))).is_some());
}

#[test]
fn a_file_that_is_not_utf8_fails() {
    let fx = open();
    fs::write(fx.source.join("bad.md"), [0xff, 0xfe, 0x00, 0x41]).unwrap();
    write(
        &fx,
        "good.md",
        &file_text(2, "good", "Good", &[("b0000002", "Text.", None)], &[]),
    );

    let reports = run(&fx, &read(&fx), None, &options(false, false));

    let failed = report_of(&reports, "bad.md");
    assert_eq!(failed.result, FileResult::Failed);
    assert_eq!(failed.reason.as_deref(), Some("the file is not UTF-8"));
    assert_eq!(report_of(&reports, "good.md").result, FileResult::Created);
}

#[test]
fn a_kind_or_a_status_that_the_schema_does_not_have_fails_the_file() {
    let fx = open();
    write(
        &fx,
        "a-status.md",
        &file_text(1, "a", "A", &[("a0000001", "Text.", None)], &[])
            .replace("status: Initial", "status: Approved"),
    );
    let reports = run(&fx, &read(&fx), None, &options(false, false));
    let failed = report_of(&reports, "a-status.md");
    assert_eq!(failed.result, FileResult::Failed);
    assert_eq!(failed.id, Some(1));
    assert_eq!(
        failed.reason.as_deref(),
        Some("status `Approved` is not a status of a task")
    );
    assert_eq!(count(&fx, "items"), 0);
}

#[test]
fn the_item_is_created_with_its_id_its_blocks_and_one_history_entry_for_each() {
    let fx = open();
    write(
        &fx,
        "a.md",
        &file_text(
            7,
            "alpha",
            "Alpha",
            &[
                ("a0000001", "# Head", None),
                ("a0000002", "Text.", None),
                ("a0000003", "More.", None),
            ],
            &[],
        ),
    );
    write(
        &fx,
        "b.md",
        &file_text(9, "beta", "Beta", &[("b0000009", "Other.", None)], &[]),
    );

    let reports = run(&fx, &read(&fx), None, &options(false, false));

    assert_eq!(report_of(&reports, "a.md").result, FileResult::Created);
    let item = read_with(&fx, |conn| items::get(conn, ItemId(7))).expect("the item has its id");
    assert_eq!(
        (item.title.as_str(), item.slug.as_str()),
        ("Alpha", "alpha")
    );
    assert_eq!((item.version, item.source.as_deref()), (3, Some("work")));
    assert_eq!(item.created_at, "2026-11-01T10:00:00Z");
    assert_eq!(item.updated_at, "2026-11-01T11:00:00Z");
    assert_eq!(item.tags, ["rust"]);
    assert_eq!(ids_of(&fx, ItemId(7)), ["a0000001", "a0000002", "a0000003"]);
    assert_eq!(blocks_of(&fx, ItemId(7))[0].kind, BlockKind::Heading);
    assert_eq!(
        blocks_of(&fx, ItemId(7))[0].created_at,
        "2026-11-01T10:00:00Z"
    );
    assert_eq!(
        operations(&fx, ItemId(7)),
        [
            "item_create",
            "block_insert",
            "block_insert",
            "block_insert"
        ]
    );
    // One row in `transactions` for each file, and one for the write of the use case.
    assert_eq!(count(&fx, "transactions"), 3);
    assert_eq!(count(&fx, "history"), 6);
    let rows = read_with(&fx, |conn| history::for_item(conn, ItemId(7)));
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].seq, rows[1].seq);
    assert_eq!(rows[0].identity.id, 1);
    // The `after` of an entry is the full state of the entity (decision 24).
    assert_eq!(rows[3].after.as_ref().unwrap()["entity"], "item");
    assert_eq!(rows[3].after.as_ref().unwrap()["state"]["id"], 7);
    assert_eq!(rows[0].after.as_ref().unwrap()["entity"], "block");
    assert_eq!(rows[0].after.as_ref().unwrap()["state"]["id"], "a0000003");
}

#[test]
fn a_new_gate_is_open_and_a_gate_that_is_not_open_makes_the_block_common() {
    let fx = open();
    make_gate(&fx, "old", GateState::Released);
    write(
        &fx,
        "a.md",
        &file_text(
            1,
            "a",
            "A",
            &[
                ("a0000001", "One.", Some("review")),
                ("a0000002", "Two.", Some("old")),
                ("a0000003", "Three.", None),
            ],
            &[],
        ),
    );

    run(&fx, &read(&fx), None, &options(false, false));

    let review = read_with(&fx, |conn| gates::get_by_label(conn, "review")).unwrap();
    assert_eq!(review.state, GateState::Open);
    assert_eq!(review.created_at, NOW);
    let gates: Vec<Option<String>> = blocks_of(&fx, ItemId(1))
        .into_iter()
        .map(|block| block.gate)
        .collect();
    assert_eq!(gates, [Some("review".to_string()), None, None]);
}

/// The ids of the items, in the order of the ids.
fn item_ids(fx: &Fixture) -> Vec<i64> {
    read_with(fx, |conn| {
        Ok(items::list(conn, items::ItemFilter::default())?
            .into_iter()
            .map(|item| item.id.0)
            .collect())
    })
}

/// The relation rows of the item `id` as `(from, type, to, dangling)`.
fn relation_rows(fx: &Fixture, id: ItemId) -> Vec<(i64, String, i64, bool)> {
    let mut rows: Vec<(i64, String, i64, bool)> = read_with(fx, |conn| relations::both(conn, id))
        .into_iter()
        .map(|row| (row.from.0, row.type_.0, row.to.0, row.dangling))
        .collect();
    rows.sort();
    rows
}

/// The errors of the reports, as `(path, reason)`.
fn failures(reports: &[ReportFile]) -> Vec<(String, String)> {
    reports
        .iter()
        .filter(|report| report.result == FileResult::Failed)
        .map(|report| {
            (
                report.path.to_string_lossy().into_owned(),
                report.reason.clone().unwrap_or_default(),
            )
        })
        .collect()
}

#[test]
fn an_unknown_relation_type_and_kinds_that_do_not_agree_are_skipped_with_a_warning() {
    let fx = open();
    // `nope` is not a type of the schema. `has-plan` goes from a task to a plan only.
    write(
        &fx,
        "a.md",
        &file_text(
            1,
            "a",
            "A",
            &[("a0000001", "Text.", None)],
            &[("nope", 900), ("has-plan", 901)],
        ),
    );

    let reports = run(&fx, &read(&fx), None, &options(false, false));

    assert_eq!(
        report_of(&reports, "a.md").warnings,
        [
            format!("{RELATION_SKIPPED}: nope"),
            format!("{RELATION_SKIPPED}: has-plan")
        ]
    );
    assert!(relation_rows(&fx, ItemId(1)).is_empty());
    assert_eq!(count(&fx, "dangling_relations"), 0);
}

#[test]
fn a_relation_to_an_item_that_is_not_in_the_database_is_dangling_then_a_relation() {
    let fx = open();
    write(
        &fx,
        "a.md",
        &file_text(
            1,
            "a",
            "A",
            &[("a0000001", "Text.", None)],
            &[("see-also", 999)],
        ),
    );

    run(&fx, &read(&fx), None, &options(false, false));

    assert_eq!(
        relation_rows(&fx, ItemId(1)),
        [(1, "see-also".to_string(), 999, true)]
    );
    assert_eq!(operations(&fx, ItemId(1)), ["item_create", "block_insert"]);

    // The second import brings the item 999: the dangling relation becomes a relation.
    write(
        &fx,
        "b.md",
        &file_text(999, "nine", "Nine", &[("b0000999", "Text.", None)], &[]),
    );
    let reports = run(&fx, &read(&fx), None, &options(false, false));

    assert_eq!(report_of(&reports, "a.md").result, FileResult::Skipped);
    assert_eq!(report_of(&reports, "b.md").result, FileResult::Created);
    assert_eq!(
        relation_rows(&fx, ItemId(1)),
        [(1, "see-also".to_string(), 999, false)]
    );
    assert_eq!(count(&fx, "dangling_relations"), 0);
    // The entry of the relation that came is on the item that starts the relation.
    assert!(operations(&fx, ItemId(1)).contains(&"relation_add".to_string()));
    assert!(!operations(&fx, ItemId(999)).contains(&"relation_add".to_string()));
}

#[test]
fn a_task_with_a_relation_by_id_to_a_ticket_that_is_not_there_is_dangling_without_a_warning() {
    let fx = open();
    // The section of the relations gives the kind of the target, which is in no store.
    let mut text = file_text(
        1,
        "a",
        "A",
        &[("a0000001", "Text.", None)],
        &[("tracks-ticket", 999)],
    );
    text.push_str(
        "<!-- nz-relations -->\n## Relations\n\n- tracks-ticket \u{2192} #999 ticket: PRINTER-999\n",
    );
    write(&fx, "a.md", &text);

    let reports = run(&fx, &read(&fx), None, &options(false, false));

    assert_eq!(report_of(&reports, "a.md").warnings, Vec::<String>::new());
    let dangling: Vec<(i64, String, i64)> = read_with(&fx, |conn| {
        Ok(relations::dangling(conn, ItemId(1))?
            .into_iter()
            .map(|row| (row.from.0, row.type_.0, row.to.0))
            .collect())
    });
    assert_eq!(dangling, [(1, "tracks-ticket".to_string(), 999)]);

    // The second import brings the ticket 999: the dangling relation becomes a relation.
    let ticket = "---\nformat: nazarick-full\nformat_version: 1\nid: 999\nkind: ticket\n\
         slug: nine\ntitle: Nine\nstatus: Active\nproject: null\ntags: []\nversion: 1\n\
         source: work\nfields: {}\ncreated_at: 2026-11-01T10:00:00Z\n\
         updated_at: 2026-11-01T10:00:00Z\ndefault_origin: human\nrelations: []\n---\n\n\
         Text.\n<!-- nz:b0000999 -->\n";
    write(&fx, "b.md", ticket);
    let reports = run(&fx, &read(&fx), None, &options(false, false));

    assert_eq!(
        report_of(&reports, "b.md").result,
        FileResult::Created,
        "the report of `b.md`: {:?}",
        report_of(&reports, "b.md")
    );
    assert_eq!(
        relation_rows(&fx, ItemId(1)),
        [(1, "tracks-ticket".to_string(), 999, false)]
    );
    assert_eq!(count(&fx, "dangling_relations"), 0);
}

#[test]
fn a_link_that_resolves_to_no_file_of_the_manifest_gives_a_warning() {
    let fx = open();
    let mut text = file_text(1, "a", "A", &[("a0000001", "Text.", None)], &[]);
    // A relation section with an incoming link, below the body.
    text.push_str("<!-- nz-relations -->\n## Relations\n\n- parent-task \u{2190} [[no-such-file|No such file]]\n");
    write(&fx, "a.md", &text);

    let reports = run(&fx, &read(&fx), None, &options(false, false));

    assert_eq!(report_of(&reports, "a.md").result, FileResult::Created);
    assert_eq!(
        report_of(&reports, "a.md").warnings,
        [RELATION_TARGET_UNKNOWN.to_string()]
    );
    assert!(relation_rows(&fx, ItemId(1)).is_empty());
}

/// The text of a file of a task with the project `project` in place of `null`.
fn in_project(text: &str, project: &str) -> String {
    text.replace("project: null", &format!("project: {project}"))
}

/// Puts the item `id` of the store in the project `project`.
fn move_to(fx: &Fixture, id: ItemId, project: &str) {
    fx.store
        .write(1, |tx, _| {
            items::update_versioned(
                tx,
                id,
                1,
                items::ItemChanges {
                    slug: None,
                    title: None,
                    project: Some(Some(project.to_string())),
                    status: None,
                    source: None,
                    fields: None,
                    now: NOW.to_string(),
                },
            )
        })
        .unwrap();
}

/// The item `id` of the store, when it is there.
fn stored(fx: &Fixture, id: i64) -> Option<nazarick_core::model::Item> {
    read_with(fx, |conn| items::get(conn, ItemId(id)))
}

#[test]
fn two_files_with_the_same_slug_in_two_projects_are_imported() {
    let fx = open();
    write(
        &fx,
        "one.md",
        &in_project(
            &file_text(101, "shared", "One", &[("a0000001", "One.", None)], &[]),
            "nazarick",
        ),
    );
    write(
        &fx,
        "two.md",
        &in_project(
            &file_text(102, "shared", "Two", &[("a0000002", "Two.", None)], &[]),
            "sample_app",
        ),
    );

    let reports = run(&fx, &read(&fx), None, &options(false, false));

    assert_eq!(report_of(&reports, "one.md").result, FileResult::Created);
    assert_eq!(report_of(&reports, "two.md").result, FileResult::Created);
    for (id, project) in [(101, "nazarick"), (102, "sample_app")] {
        let item = stored(&fx, id).unwrap();
        assert_eq!(item.slug, "shared");
        assert_eq!(item.project.as_deref(), Some(project));
    }
}

#[test]
fn a_slug_that_is_on_another_item_of_the_scope_fails_the_file() {
    let fx = open();
    // A `memory` of the project `nazarick` has the slug `shared`. The file is a `task`:
    // another kind, the same scope.
    let other = put(
        &fx.store,
        Kind::Memory,
        "shared",
        "Shared",
        "Active",
        &[],
        &[],
    );
    move_to(&fx, other, "nazarick");

    // The same scope: the file fails, and the reason names the slug.
    let text = in_project(&file_text(102, "shared", "Shared", &[], &[]), "nazarick");
    write(&fx, "same.md", &text);
    let reports = run(&fx, &read(&fx), None, &options(false, false));
    assert_eq!(report_of(&reports, "same.md").result, FileResult::Failed);
    assert_eq!(
        report_of(&reports, "same.md").reason.as_deref(),
        Some("the slug `shared` is on another item")
    );
    assert!(stored(&fx, 102).is_none());

    // Another scope: the slug is free there.
    let in_sample_app = in_project(&file_text(102, "shared", "Shared", &[], &[]), "sample_app");
    write(&fx, "same.md", &in_sample_app);
    let reports = run(&fx, &read(&fx), None, &options(false, false));
    assert_eq!(report_of(&reports, "same.md").result, FileResult::Created);

    // Two files of one run with the same slug in one scope: the two fail, since the scope
    // has the slug on the memory.
    write(
        &fx,
        "same.md",
        &in_project(&file_text(105, "shared", "Same", &[], &[]), "nazarick"),
    );
    write(
        &fx,
        "later.md",
        &in_project(&file_text(104, "shared", "Later", &[], &[]), "nazarick"),
    );
    let reports = run(&fx, &read(&fx), None, &options(false, false));
    assert_eq!(report_of(&reports, "same.md").result, FileResult::Failed);
    assert_eq!(report_of(&reports, "later.md").result, FileResult::Failed);
    assert!(stored(&fx, 104).is_none());
}

#[test]
fn without_replace_the_item_is_skipped_with_the_reason_exists() {
    let fx = open();
    let id = seed(
        &fx,
        "a",
        "A",
        &[(
            "a0000001",
            "Old.",
            BlockKind::Paragraph,
            Gap::Blank,
            None,
            Origin::Human,
        )],
    );
    write(
        &fx,
        "a.md",
        &file_text(id.0, "a", "A", &[("a0000001", "New.", None)], &[]),
    );
    let before = count(&fx, "history");

    let reports = run(&fx, &read(&fx), None, &options(false, false));

    let skipped = report_of(&reports, "a.md");
    assert_eq!(skipped.result, FileResult::Skipped);
    assert_eq!(skipped.reason.as_deref(), Some(EXISTS));
    assert_eq!(skipped.id, Some(id.0));
    assert_eq!(blocks_of(&fx, id)[0].markdown, "Old.");
    assert_eq!(count(&fx, "history"), before);
    assert_eq!(count(&fx, "transactions"), 2);
}

#[test]
fn with_replace_an_item_that_differs_is_replaced_whole_and_recorded() {
    let fx = open();
    let id = seed(
        &fx,
        "a",
        "A",
        &[
            (
                "a0000001",
                "Old one.",
                BlockKind::Paragraph,
                Gap::Blank,
                None,
                Origin::Human,
            ),
            (
                "a0000002",
                "Old two.",
                BlockKind::Paragraph,
                Gap::Blank,
                None,
                Origin::Human,
            ),
        ],
    );
    write(
        &fx,
        "a.md",
        &file_text(
            id.0,
            "a",
            "A new title",
            &[
                ("a0000001", "New one.", Some("review")),
                ("c0000003", "New three.", None),
            ],
            &[("see-also", 555)],
        ),
    );

    let reports = run(&fx, &read(&fx), None, &options(false, true));

    let updated = report_of(&reports, "a.md");
    assert_eq!(updated.result, FileResult::Updated);
    assert_eq!(updated.reason.as_deref(), Some(REPLACED));
    let item = read_with(&fx, |conn| items::get(conn, id)).unwrap();
    assert_eq!(item.title, "A new title");
    assert_eq!(item.tags, ["rust"]);
    assert_eq!(ids_of(&fx, id), ["a0000001", "c0000003"]);
    assert_eq!(blocks_of(&fx, id)[0].gate.as_deref(), Some("review"));
    assert_eq!(
        operations(&fx, id),
        [
            "block_delete",
            "block_delete",
            "set_title",
            "set_tags",
            "item_replace",
            "block_insert",
            "block_insert",
        ]
    );
    assert_eq!(
        relation_rows(&fx, id),
        [(id.0, "see-also".to_string(), 555, true)]
    );
}

#[test]
fn an_equal_file_with_replace_is_unchanged() {
    let fx = open();
    let id = seed(
        &fx,
        "a",
        "A",
        &[(
            "a0000001",
            "Old.",
            BlockKind::Paragraph,
            Gap::Blank,
            None,
            Origin::Human,
        )],
    );
    write(&fx, "a.md", &file_of(&fx, id));
    let before = count(&fx, "history");

    let reports = run(&fx, &read(&fx), None, &options(false, true));

    assert_eq!(report_of(&reports, "a.md").result, FileResult::Unchanged);
    assert_eq!(report_of(&reports, "a.md").reason, None);
    assert_eq!(count(&fx, "history"), before);
    assert_eq!(count(&fx, "transactions"), 2);
}

#[test]
fn a_block_id_that_is_on_an_other_item_gets_a_new_id() {
    let fx = open();
    let other = seed(
        &fx,
        "other",
        "Other",
        &[(
            "a0000001",
            "Other.",
            BlockKind::Paragraph,
            Gap::Blank,
            None,
            Origin::Human,
        )],
    );
    write(
        &fx,
        "a.md",
        &file_text(
            50,
            "a",
            "A",
            &[("a0000001", "Mine.", None), ("b0000002", "Too.", None)],
            &[],
        ),
    );

    let reports = run(&fx, &read(&fx), None, &options(false, false));

    let created = report_of(&reports, "a.md");
    assert_eq!(created.result, FileResult::Created);
    assert_eq!(created.warnings, [BLOCK_ID_CHANGED.to_string()]);
    let ids = ids_of(&fx, ItemId(50));
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], "a0000001");
    assert_eq!(ids[1], "b0000002");
    // The block of the other item does not change.
    assert_eq!(ids_of(&fx, other), ["a0000001"]);
}

#[test]
fn a_dry_run_changes_nothing_and_the_counts_are_right() {
    let fx = open();
    let id = seed(
        &fx,
        "a",
        "A",
        &[(
            "a0000001",
            "Old.",
            BlockKind::Paragraph,
            Gap::Blank,
            None,
            Origin::Human,
        )],
    );
    let existing = file_of(&fx, id);
    write(&fx, "b-existing.md", &existing);
    write(
        &fx,
        "c-new.md",
        &file_text(3, "c", "C", &[("c0000003", "Text.", Some("review"))], &[]),
    );
    write(&fx, "d-bad.md", "no frontmatter");
    let before = (
        count(&fx, "items"),
        count(&fx, "blocks"),
        count(&fx, "history"),
        count(&fx, "transactions"),
        count(&fx, "gates"),
    );

    let files = read(&fx);
    let reports = run(&fx, &files, None, &options(true, true));

    assert_eq!(
        counts(&ImportReport::new("source", true, reports.clone())),
        ImportCounts {
            unchanged: 1,
            created: 1,
            failed: 1,
            ..ImportCounts::default()
        }
    );
    assert_eq!(
        failures(&reports),
        [(
            "d-bad.md".to_string(),
            "line 1: frontmatter: the file has no frontmatter at its start".to_string()
        )]
    );
    let after = (
        count(&fx, "items"),
        count(&fx, "blocks"),
        count(&fx, "history"),
        count(&fx, "transactions"),
        count(&fx, "gates"),
    );
    // The write of the use case has its row; the import adds none.
    assert_eq!(
        after,
        (before.0, before.1, before.2, before.3 + 1, before.4)
    );
    assert!(read_with(&fx, |conn| items::get(conn, ItemId(3))).is_none());
}

#[test]
fn a_report_with_a_failed_file_has_failures() {
    let fx = open();
    write(&fx, "a.md", "no frontmatter");
    write(
        &fx,
        "b.md",
        &file_text(2, "b", "B", &[("b0000002", "Text.", None)], &[]),
    );

    let reports = run(&fx, &read(&fx), None, &options(false, false));

    assert!(ImportReport::new("source", false, reports).has_failures());
    write(
        &fx,
        "a.md",
        &file_text(1, "a", "A", &[("a0000001", "Text.", None)], &[]),
    );
    let reports = run(&fx, &read(&fx), None, &options(false, false));
    assert!(!ImportReport::new("source", false, reports).has_failures());
    assert_eq!(item_ids(&fx), [1, 2]);
}

/// The profile of the export of the round trip: the default layout, and `{id}-{slug}.md`.
fn profile(to: &Path, flavor: ProfileFlavor) -> ExportProfile {
    ExportProfile {
        name: "main".to_string(),
        flavor,
        to: to.to_path_buf(),
        where_: ExportFilter::default(),
        layout: std::collections::BTreeMap::new(),
        file_name: "{id}-{slug}.md".to_string(),
    }
}

/// Makes three items in the store of `fx`: two tasks and a document, with blocks of several
/// kinds, gaps, tags, a gated block, an agent origin, and relations in the two directions
/// between the two tasks, and from a task to the document. Returns their ids.
fn three_items(fx: &Fixture) -> Vec<ItemId> {
    make_gate(fx, "review", GateState::Open);
    let agent = Origin::Agent {
        name: "code".to_string(),
        workspace: "ws-one".to_string(),
        branch: "feature/x".to_string(),
    };
    let alpha = put(
        &fx.store,
        Kind::Task,
        "alpha",
        "Alpha",
        "Initial",
        &["rust", "export"],
        &[
            (
                "a0000001",
                "# Head",
                BlockKind::Heading,
                Gap::Blank,
                None,
                Origin::Human,
            ),
            (
                "a0000002",
                "The text.",
                BlockKind::Paragraph,
                Gap::Blank,
                None,
                Origin::Human,
            ),
            (
                "a0000003",
                "- read the spec",
                BlockKind::ListItem,
                Gap::Blank,
                None,
                Origin::Human,
            ),
            (
                "a0000004",
                "- write the tests",
                BlockKind::ListItem,
                Gap::Newline,
                None,
                Origin::Human,
            ),
            (
                "a0000005",
                "```rust\nfn main() {}\n```",
                BlockKind::CodeBlock,
                Gap::Blank,
                None,
                agent.clone(),
            ),
            (
                "a0000006",
                "> Quoted.",
                BlockKind::Quote,
                Gap::Blank,
                None,
                Origin::Human,
            ),
            (
                "a0000007",
                "The draft.",
                BlockKind::Paragraph,
                Gap::Blank,
                Some("review"),
                agent.clone(),
            ),
        ],
    );
    let beta = put(
        &fx.store,
        Kind::Task,
        "beta",
        "Beta",
        "Draft",
        &[],
        &[
            (
                "b0000001",
                "First.",
                BlockKind::Paragraph,
                Gap::Blank,
                None,
                Origin::Human,
            ),
            (
                "b0000002",
                "Second.",
                BlockKind::Paragraph,
                Gap::Blank,
                None,
                agent,
            ),
        ],
    );
    let gamma = put(
        &fx.store,
        Kind::Doc,
        "gamma",
        "Gamma",
        "Active",
        &["doc"],
        &[(
            "c0000001",
            "The document.",
            BlockKind::Paragraph,
            Gap::Blank,
            None,
            Origin::Human,
        )],
    );
    fx.store
        .write(1, |tx, _| {
            let see_also = nazarick_core::model::RelationType("see-also".to_string());
            let has_requirement = nazarick_core::model::RelationType("has-requirement".to_string());
            relations::add(tx, alpha, &see_also, beta, NOW)?;
            relations::add(tx, beta, &see_also, alpha, NOW)?;
            relations::add(tx, alpha, &has_requirement, gamma, NOW)
        })
        .unwrap();
    vec![alpha, beta, gamma]
}

#[test]
fn the_export_of_three_items_imports_into_an_empty_store_with_the_same_items() {
    for flavor in [ProfileFlavor::Obsidian, ProfileFlavor::Plain] {
        let from = open();
        let ids = three_items(&from);
        let export = from.dir.path().join("export");
        let report = from
            .store
            .read(|conn| {
                run_export(
                    conn,
                    &profile(&export, flavor),
                    &ExportOptions {
                        include_phantom: true,
                        prune: false,
                        dry_run: false,
                    },
                    NOW,
                )
            })
            .unwrap();
        assert_eq!(report.written.len(), 3, "{flavor:?}");
        assert!(report.skipped_items.is_empty(), "{flavor:?}");

        // The import of the directory of the export into an empty store.
        let to = open();
        let files = read_source(&export, None, &[]).unwrap();
        assert_eq!(files.len(), 3, "{flavor:?}");
        assert!(files.iter().all(|file| file.parsed.is_ok()), "{flavor:?}");
        let manifest = read_manifest_of(&export)
            .unwrap()
            .expect("the export has a manifest");
        let reports = run(&to, &files, Some(&manifest), &options(false, false));
        for report in &reports {
            assert_eq!(
                report.result,
                FileResult::Created,
                "{flavor:?}: {:?}",
                report.path
            );
            assert!(report.warnings.is_empty(), "{flavor:?}: {:?}", report.path);
        }

        // Each item of the new store is the item of the first store, field by field and
        // block by block, with the times of the blocks and the gates.
        for id in &ids {
            let before = read_with(&from, |conn| load_item(conn, *id));
            let after = read_with(&to, |conn| load_item(conn, *id));
            assert_eq!(after, before, "{flavor:?}: the item {}", id.0);
            assert_eq!(
                blocks_of(&to, *id),
                blocks_of(&from, *id),
                "{flavor:?}: the blocks of {}",
                id.0
            );
            // The first task has three relations, the second two, and the document one.
            assert_eq!(
                ids.iter()
                    .map(|id| read_with(&to, |conn| load_item(conn, *id)).relations.len())
                    .collect::<Vec<usize>>(),
                [3, 2, 1],
                "{flavor:?}"
            );
        }
        let before = read_with(&from, |conn| gates::get_by_label(conn, "review")).unwrap();
        let after = read_with(&to, |conn| gates::get_by_label(conn, "review")).unwrap();
        assert_eq!(after, before, "{flavor:?}: the gate");
        assert_eq!(
            relation_rows(&to, ids[0]),
            relation_rows(&from, ids[0]),
            "{flavor:?}"
        );
        assert_eq!(
            relation_rows(&to, ids[1]),
            relation_rows(&from, ids[1]),
            "{flavor:?}"
        );
        assert_eq!(count(&to, "dangling_relations"), 0, "{flavor:?}");
        assert_eq!(
            operations(&to, ids[0]),
            [
                "item_create",
                "block_insert",
                "block_insert",
                "block_insert",
                "block_insert",
                "block_insert",
                "block_insert",
                "block_insert",
                "relation_add",
                "relation_add"
            ],
            "{flavor:?}"
        );
    }
}

#[test]
fn the_relations_of_the_round_trip_are_links_that_the_manifest_resolves() {
    let fx = open();
    let ids = three_items(&fx);
    let export = fx.dir.path().join("export");
    fx.store
        .read(|conn| {
            run_export(
                conn,
                &profile(&export, ProfileFlavor::Obsidian),
                &ExportOptions {
                    include_phantom: true,
                    prune: false,
                    dry_run: false,
                },
                NOW,
            )
        })
        .unwrap();
    // The file of the first task has its two outgoing relations in the frontmatter, and the
    // incoming relation of the second task is a wikilink.
    let text = text_at(&export, &format!("task/{}-alpha.md", ids[0].0));
    assert!(
        text.contains(&format!("[[{}-beta|Beta]]", ids[1].0)),
        "{text}"
    );
    let text = text_at(&export, &format!("task/{}-beta.md", ids[1].0));
    assert!(
        text.contains(&format!("[[{}-alpha|Alpha]]", ids[0].0)),
        "{text}"
    );
    // Without the manifest, the link resolves to no item: the relation is lost with a warning.
    let files = read_source(&export, None, &[]).unwrap();
    let reports = run(&open_for(&fx), &files, None, &options(false, false));
    let beta = report_of(&reports, &format!("task/{}-beta.md", ids[1].0));
    assert_eq!(beta.warnings, [RELATION_TARGET_UNKNOWN.to_string()]);
}

#[test]
fn the_report_of_the_import_is_in_the_order_of_the_paths_and_not_of_the_ids() {
    let fx = open();
    // The files are in 2 directories. The alphabetical order of the paths is not the order
    // of the ids.
    write(
        &fx,
        "task/40-delta.md",
        &file_text(40, "delta", "Delta", &[], &[]),
    );
    write(
        &fx,
        "ticket/30-gamma.md",
        &file_text(30, "gamma", "Gamma", &[], &[]),
    );
    write(
        &fx,
        "ticket/20-beta.md",
        &file_text(20, "beta", "Beta", &[], &[("see-also", 10)]),
    );
    write(
        &fx,
        "task/10-alpha.md",
        &file_text(10, "alpha", "Alpha", &[], &[]),
    );

    let files = read(&fx);
    let reports = run(&fx, &files, None, &options(false, false));
    let paths: Vec<PathBuf> = reports.iter().map(|report| report.path.clone()).collect();
    assert_eq!(
        paths,
        [
            PathBuf::from("task/10-alpha.md"),
            PathBuf::from("task/40-delta.md"),
            PathBuf::from("ticket/20-beta.md"),
            PathBuf::from("ticket/30-gamma.md"),
        ]
    );
    assert_eq!(
        reports.iter().map(|report| report.id).collect::<Vec<_>>(),
        [Some(10), Some(40), Some(20), Some(30)]
    );
}

/// A second store in the directory of `fx`, for an import with no manifest.
fn open_for(fx: &Fixture) -> Fixture {
    let store = Store::open(&fx.dir.path().join("other.db"), "ada", None).unwrap();
    Fixture {
        dir: tempfile::tempdir().unwrap(),
        store,
        source: fx.source.clone(),
        schema: Schema::build(&Config::default()).unwrap(),
    }
}
