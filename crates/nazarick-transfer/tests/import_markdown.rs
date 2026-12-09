//! The tests of the import of a `markdown` source (phase 6a-2). Each test uses a store and a
//! directory of sources in a directory of `tempfile::tempdir`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use nazarick_core::config::{
    Config, FieldConfig, FieldFrom, ImportKey, KindConfig, LinksRule, MarkdownSource,
    ProjectConfig, ProjectRule, SourceConfig, SourceFormat, StatusRule, TitleRule,
};
use nazarick_core::error::Result;
use nazarick_core::model::{
    Block, BlockId, BlockKind, FieldType, Gap, GateState, Item, ItemId, Kind, Origin,
};
use nazarick_core::schema::Schema;
use nazarick_store::error_map::SqlResultExt;
use nazarick_store::ids;
use nazarick_store::repo::{blocks, gates, import_keys, items, relations};
use nazarick_store::rusqlite::{Connection, Transaction, params};
use nazarick_store::store::Store;
use nazarick_transfer::import_full::ImportOptions;
use nazarick_transfer::import_markdown::{
    DUPLICATE_KEY, MarkdownFile, UNREADABLE_ENCODING, import_markdown, read_markdown_source,
};
use nazarick_transfer::report::{FileResult, ReportFile, UnresolvedLink};

const NOW: &str = "2026-11-28T10:00:00.000Z";

/// A store, the config, the schema, and the directory of the sources of a test.
struct Fixture {
    dir: tempfile::TempDir,
    store: Store,
    config: Config,
    schema: Schema,
}

/// The frontmatter of the file `tasks/one.md`.
const FRONT: &str = "---\nname: One task\nproject: nazarick\nowner: Alice\n---\n";

/// The body of the file `tasks/one.md`.
const ONE: &str = "# One\n\nPara A.\n\nPara B.\n\nPara C.\n";

/// The text of the file `tasks/sub/two.md`.
const TWO: &str = "---\nname: Two\nproject: nazarick\n---\nSecond task.\n";

/// The text of the file `tasks/plans/alpha.md`.
const ALPHA: &str = "---\nname: Alpha\n---\n# Alpha\n\nThe plan.\n";

/// The config of the tests: the projects `nazarick` and `sample_app`, the source `tasks`
/// (kind `task`, the links are relations) and the source `plans` (kind `plan`), with the
/// files below `root`.
/// The directory of the source `plans` is `tasks/` below it: a link `plans/alpha.md` of a
/// task names the key of the plan.
fn config(root: &Path) -> Config {
    let mut config = Config::default();
    // Two projects: the tests have the same slug in the two.
    for project in ["nazarick", "sample_app"] {
        config.projects.insert(
            project.to_string(),
            ProjectConfig {
                trunk: "main".to_string(),
                workspaces: Vec::new(),
                ..ProjectConfig::default()
            },
        );
    }
    let mut fields = BTreeMap::new();
    fields.insert(
        "owner".to_string(),
        FieldFrom {
            from: "owner".to_string(),
        },
    );
    config.kinds.insert(
        Kind::Task,
        KindConfig {
            fields: vec![FieldConfig {
                name: "owner".to_string(),
                type_: FieldType::Text,
                required: false,
            }],
            statuses: Vec::new(),
        },
    );
    config.sources.push(SourceConfig {
        name: "tasks".to_string(),
        format: SourceFormat::Markdown,
        path: root.join("tasks"),
        glob: "**/*.md".to_string(),
        exclude: vec!["plans/**".to_string()],
        markdown: Some(MarkdownSource {
            kind: Kind::Task,
            key: ImportKey::Path,
            title: TitleRule::FromField("name".to_string()),
            project: ProjectRule::FromField("project".to_string()),
            status: StatusRule::Default,
            fields,
            links: LinksRule::Relations,
            archive_missing: false,
        }),
    });
    config.sources.push(SourceConfig {
        name: "plans".to_string(),
        format: SourceFormat::Markdown,
        path: root.join("tasks"),
        glob: "plans/**".to_string(),
        exclude: Vec::new(),
        markdown: Some(MarkdownSource {
            kind: Kind::Plan,
            key: ImportKey::Path,
            title: TitleRule::FromField("name".to_string()),
            project: ProjectRule::None,
            status: StatusRule::Default,
            fields: BTreeMap::new(),
            links: LinksRule::None,
            archive_missing: false,
        }),
    });
    config
}

/// Opens a store in a temporary directory, with the files of the sources below it.
fn open() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let config = config(dir.path());
    let schema = Schema::build(&config).unwrap();
    fs::create_dir_all(dir.path().join("tasks/sub")).unwrap();
    fs::create_dir_all(dir.path().join("tasks/plans")).unwrap();
    Fixture {
        dir,
        store,
        config,
        schema,
    }
}

/// Writes `bytes` at `relative` below the directory of a source.
fn write(fx: &Fixture, relative: &str, bytes: &[u8]) {
    let path = fx.dir.path().join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// Removes the file at `relative`.
fn remove(fx: &Fixture, relative: &str) {
    fs::remove_file(fx.dir.path().join(relative)).unwrap();
}

/// Reads the source `name`.
fn read(fx: &Fixture, name: &str) -> Vec<MarkdownFile> {
    let source = fx.config.sources.iter().find(|s| s.name == name).unwrap();
    read_markdown_source(&fx.schema, &fx.config, source).unwrap()
}

/// Runs the import of the source `name` inside one transaction of the store.
fn run(fx: &Fixture, name: &str, dry_run: bool, replace: bool) -> Vec<ReportFile> {
    let files = read(fx, name);
    let source = fx.config.sources.iter().find(|s| s.name == name).unwrap();
    fx.store
        .transaction(|tx| {
            import_markdown(
                tx,
                &fx.schema,
                &fx.config,
                source,
                &files,
                &ImportOptions { dry_run, replace },
                NOW,
                1,
            )
        })
        .unwrap()
}

/// The report of the file at `path`.
fn report_of<'a>(reports: &'a [ReportFile], path: &str) -> &'a ReportFile {
    reports
        .iter()
        .find(|report| report.path.to_str().unwrap() == path)
        .unwrap_or_else(|| panic!("no report for {path}: {reports:?}"))
}

/// Runs a read.
fn read_store<T>(fx: &Fixture, f: impl FnOnce(&Connection) -> Result<T>) -> T {
    fx.store.read(f).unwrap()
}

/// The items of the store, in the order of the ids.
fn all_items(fx: &Fixture) -> Vec<Item> {
    read_store(fx, |conn| {
        let mut out = Vec::new();
        for id in items::all_ids(conn)? {
            if let Some(item) = items::get(conn, id)? {
                out.push(item);
            }
        }
        Ok(out)
    })
}

/// The item with the title `title`.
fn item_titled(fx: &Fixture, title: &str) -> Item {
    all_items(fx)
        .into_iter()
        .find(|item| item.title == title)
        .unwrap_or_else(|| panic!("no item titled {title}"))
}

/// The item `id`.
fn get_item(fx: &Fixture, id: ItemId) -> Item {
    read_store(fx, |conn| items::get(conn, id)).expect("the item exists")
}

/// The blocks of the page of the item, in the order of the positions.
fn page(fx: &Fixture, id: ItemId) -> Vec<Block> {
    read_store(fx, |conn| blocks::list(conn, id))
}

/// The Markdown of the blocks of the page of the item.
fn markdowns(fx: &Fixture, id: ItemId) -> Vec<String> {
    page(fx, id)
        .iter()
        .map(|block| block.markdown.clone())
        .collect()
}

/// The operations of the history of the item `id`, in the order of the rows.
fn operations(fx: &Fixture, id: ItemId) -> Vec<String> {
    read_store(fx, |conn| {
        let mut stmt = conn
            .prepare("SELECT operation FROM history WHERE item_id = ?1 ORDER BY seq, rowid")
            .internal()?;
        let rows = stmt
            .query_map(params![id.0], |row| row.get::<_, String>(0))
            .internal()?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.internal()?);
        }
        Ok(out)
    })
}

/// The number of the rows of a table.
fn rows(fx: &Fixture, table: &str) -> i64 {
    read_store(fx, |conn| {
        conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .internal()
    })
}

/// The relations of the item `id`, as (type, other id), sorted.
fn relations_of(fx: &Fixture, id: ItemId) -> Vec<(String, i64)> {
    let mut out: Vec<(String, i64)> = read_store(fx, |conn| relations::both(conn, id))
        .into_iter()
        .map(|row| (row.type_.0, row.to.0))
        .collect();
    out.sort();
    out
}

/// The row of the import key `key` of the source `source`.
fn key_row(fx: &Fixture, source: &str, key: &str) -> import_keys::ImportKeyRow {
    read_store(fx, |conn| import_keys::get(conn, source, key)).expect("the import key exists")
}

/// Inserts a block of the item `id` by a direct insert, with the origin `origin` and the
/// gate `gate` when the label is `Some`.
fn insert_block(
    tx: &Transaction<'_>,
    id: ItemId,
    position: i64,
    markdown: &str,
    origin: Origin,
    gate: Option<&str>,
) -> BlockId {
    let gate_id = Some(gate)
        .flatten()
        .map(|label| gates::insert(tx, label, GateState::Open, NOW).unwrap().id);
    blocks::insert(
        tx,
        blocks::NewBlock {
            id: ids::next_block_id(tx).unwrap(),
            item_id: id,
            position,
            kind: BlockKind::Paragraph,
            gap_before: Gap::Blank,
            markdown: markdown.to_string(),
            gate_id,
            origin,
            now: NOW.to_string(),
        },
    )
    .unwrap()
    .id
}

/// Writes the three files of the tree.
fn write_tree(fx: &Fixture) {
    write(fx, "tasks/one.md", format!("{FRONT}{ONE}").as_bytes());
    write(fx, "tasks/sub/two.md", TWO.as_bytes());
    write(fx, "tasks/plans/alpha.md", ALPHA.as_bytes());
}

#[test]
fn the_first_run_makes_the_items_their_blocks_and_the_history() {
    let fx = open();
    write_tree(&fx);
    let reports = run(&fx, "tasks", false, false);
    assert_eq!(reports.len(), 2, "{reports:?}");
    for path in ["one.md", "sub/two.md"] {
        let report = report_of(&reports, path);
        assert_eq!(report.result, FileResult::Created);
        assert!(report.id.is_some());
        assert!(report.unresolved_links.is_empty());
    }
    // The notes of the parse are in the report: `two.md` has no key `owner`.
    assert_eq!(
        report_of(&reports, "sub/two.md").notes.len(),
        1,
        "the note of the missing field"
    );
    assert!(report_of(&reports, "one.md").notes.is_empty());

    let one = item_titled(&fx, "One task");
    assert_eq!(one.kind, Kind::Task);
    assert_eq!(one.project.as_deref(), Some("nazarick"));
    assert_eq!(one.source.as_deref(), Some("tasks"));
    assert_eq!(one.version, 1);
    assert_eq!(one.slug, "one-task");
    assert_eq!(one.fields["owner"], serde_json::json!("Alice"));
    assert_eq!(
        markdowns(&fx, one.id),
        ["# One", "Para A.", "Para B.", "Para C."]
    );
    let blocks = page(&fx, one.id);
    assert!(blocks.iter().all(|b| b.origin
        == (Origin::Import {
            source: "tasks".to_string()
        })));
    assert_eq!(blocks[0].gap_before, Gap::Blank);
    assert_eq!(blocks[3].position, 3);
    assert_eq!(
        operations(&fx, one.id),
        [
            "item_create",
            "block_insert",
            "block_insert",
            "block_insert",
            "block_insert"
        ]
    );
    // One row in `transactions` for each file of the run.
    assert_eq!(rows(&fx, "transactions"), 2);

    let key = key_row(&fx, "tasks", "tasks/one.md");
    assert_eq!(key.item_id, one.id);
    assert_eq!(key.hash.as_deref().map(str::len), Some(64));
    // The key of a file of a subdirectory.
    assert_eq!(
        key_row(&fx, "tasks", "tasks/sub/two.md").item_id,
        item_titled(&fx, "Two").id
    );
}

#[test]
fn the_second_run_gives_unchanged_and_the_same_items() {
    let fx = open();
    write_tree(&fx);
    run(&fx, "tasks", false, false);
    let before = all_items(&fx);
    let transactions = rows(&fx, "transactions");
    let history = rows(&fx, "history");

    for replace in [false, true] {
        let reports = run(&fx, "tasks", false, replace);
        for report in &reports {
            assert_eq!(
                report.result,
                FileResult::Unchanged,
                "{replace}: {report:?}"
            );
            assert!(report.reason.is_none());
        }
    }
    let after = all_items(&fx);
    assert_eq!(after.len(), before.len());
    assert_eq!(after, before, "the items did not change");
    assert_eq!(rows(&fx, "transactions"), transactions);
    assert_eq!(rows(&fx, "history"), history);
}

#[test]
fn a_change_of_the_file_updates_the_blocks_and_keeps_the_ids_of_the_blocks_that_stay() {
    let fx = open();
    write_tree(&fx);
    run(&fx, "tasks", false, false);
    let id = item_titled(&fx, "One task").id;
    let first = page(&fx, id);
    let heading = first[0].id.clone();
    let para_a = first[1].id.clone();
    let para_c = first[3].id.clone();

    // B becomes X (a replace); D and E come after C (two inserts).
    write(
        &fx,
        "tasks/one.md",
        format!("{FRONT}# One\n\nPara A.\n\nPara X.\n\nPara C.\n\nPara D.\n\nPara E.\n").as_bytes(),
    );
    let reports = run(&fx, "tasks", false, false);
    assert_eq!(report_of(&reports, "one.md").result, FileResult::Updated);
    assert_eq!(get_item(&fx, id).version, 2);
    assert_eq!(
        markdowns(&fx, id),
        [
            "# One", "Para A.", "Para X.", "Para C.", "Para D.", "Para E."
        ]
    );
    let blocks = page(&fx, id);
    assert_eq!(blocks[0].id, heading, "the heading keeps its id");
    assert_eq!(
        blocks[1].id, para_a,
        "a block without a change keeps its id"
    );
    assert_eq!(blocks[3].id, para_c);
    assert_eq!(blocks[2].updated_at, NOW);
    assert_eq!(blocks[0].updated_at, first[0].updated_at);
    assert_eq!(
        blocks[2].created_at, NOW,
        "a replaced block keeps its time of creation"
    );
    assert_eq!(
        (0..6).map(|i| blocks[i].position).collect::<Vec<_>>(),
        [0, 1, 2, 3, 4, 5]
    );

    // A is gone: a delete.
    write(
        &fx,
        "tasks/one.md",
        format!("{FRONT}# One\n\nPara X.\n\nPara C.\n").as_bytes(),
    );
    let reports = run(&fx, "tasks", false, false);
    assert_eq!(report_of(&reports, "one.md").result, FileResult::Updated);
    assert_eq!(get_item(&fx, id).version, 3);
    assert_eq!(markdowns(&fx, id), ["# One", "Para X.", "Para C."]);
    assert!(!read_store(&fx, |conn| blocks::id_exists(conn, &para_a)));
    let operations = operations(&fx, id);
    for operation in ["block_replace", "block_delete", "block_insert"] {
        assert!(
            operations.contains(&operation.to_string()),
            "{operations:?}"
        );
    }
    // The history has one entry for each change of a block.
    let block_ops: Vec<&str> = operations
        .iter()
        .filter(|op| op.starts_with("block_"))
        .map(String::as_str)
        .collect();
    // The first run: 4 inserts. The second: 1 replace, 2 inserts. The third: 3 deletes.
    assert_eq!(block_ops.len(), 4 + 3 + 3, "{block_ops:?}");
}

#[test]
fn a_change_of_the_frontmatter_replaces_the_values_with_one_history_entry_each() {
    let fx = open();
    write_tree(&fx);
    run(&fx, "tasks", false, false);
    let id = item_titled(&fx, "One task").id;
    write(
        &fx,
        "tasks/one.md",
        b"---\nname: New name\nproject: nazarick\nowner: Bob\n---\n# One\n\nPara A.\n\nPara B.\n\nPara C.\n",
    );
    let reports = run(&fx, "tasks", false, false);
    assert_eq!(report_of(&reports, "one.md").result, FileResult::Updated);
    let item = get_item(&fx, id);
    assert_eq!(item.title, "New name");
    assert_eq!(item.fields["owner"], serde_json::json!("Bob"));
    assert_eq!(item.version, 2);
    assert_eq!(item.slug, "one-task", "the slug does not change");
    let operations = operations(&fx, id);
    assert_eq!(operations.iter().filter(|op| *op == "set_title").count(), 1);
    assert_eq!(
        operations.iter().filter(|op| *op == "set_fields").count(),
        1
    );
    assert!(!operations.contains(&"set_status".to_string()));
    assert_eq!(page(&fx, id).len(), 4, "the blocks did not change");
    assert_eq!(
        rows(&fx, "transactions"),
        3,
        "one row for each file that changes"
    );
}

#[test]
fn a_block_with_a_gate_and_a_block_of_an_agent_stay_after_the_blocks_of_the_file() {
    let fx = open();
    write_tree(&fx);
    run(&fx, "tasks", false, false);
    let id = item_titled(&fx, "One task").id;
    let (gated, agent) = fx
        .store
        .transaction(|tx| {
            // The block of the agent goes between the blocks of the file.
            let agent = insert_block(
                tx,
                id,
                1,
                "From the agent.",
                Origin::Agent {
                    name: "bob".to_string(),
                    workspace: "ws".to_string(),
                    branch: "main".to_string(),
                },
                None,
            );
            let gated = insert_block(
                tx,
                id,
                6,
                "Behind a gate.",
                Origin::Import {
                    source: "tasks".to_string(),
                },
                Some("review"),
            );
            Ok((gated, agent))
        })
        .unwrap();
    assert_eq!(page(&fx, id).len(), 6);

    write(
        &fx,
        "tasks/one.md",
        format!("{FRONT}# One\n\nPara A.\n\nPara X.\n\nPara C.\n").as_bytes(),
    );
    let reports = run(&fx, "tasks", false, false);
    assert_eq!(report_of(&reports, "one.md").result, FileResult::Updated);
    let blocks = page(&fx, id);
    assert_eq!(
        markdowns(&fx, id),
        [
            "# One",
            "Para A.",
            "Para X.",
            "Para C.",
            "From the agent.",
            "Behind a gate."
        ]
    );
    let agent_block = blocks.iter().find(|b| b.id == agent).unwrap();
    assert_eq!(agent_block.gate, None);
    assert!(matches!(agent_block.origin, Origin::Agent { .. }));
    assert_eq!(agent_block.gap_before, Gap::Blank);
    let gated_block = blocks.iter().find(|b| b.id == gated).unwrap();
    assert_eq!(gated_block.gate.as_deref(), Some("review"));
    assert_eq!(gated_block.markdown, "Behind a gate.");
    assert_eq!(
        (0..6).map(|i| blocks[i].position).collect::<Vec<_>>(),
        [0, 1, 2, 3, 4, 5]
    );
}

#[test]
fn a_file_that_is_gone_is_missing_then_archived_then_the_item_comes_back() {
    let mut fx = open();
    write_tree(&fx);
    run(&fx, "tasks", false, false);
    let one = item_titled(&fx, "One task").id;
    let count = all_items(&fx).len();

    remove(&fx, "tasks/one.md");
    let reports = run(&fx, "tasks", false, false);
    let missing = report_of(&reports, "one.md");
    assert_eq!(missing.result, FileResult::Missing);
    assert_eq!(missing.id, Some(one.0));
    assert!(get_item(&fx, one).deleted_at.is_none(), "the item stays");
    assert_eq!(all_items(&fx).len(), count);

    // `archive_missing: true`.
    fx.config.sources[0]
        .markdown
        .as_mut()
        .unwrap()
        .archive_missing = true;
    let transactions = rows(&fx, "transactions");
    let reports = run(&fx, "tasks", false, false);
    assert_eq!(report_of(&reports, "one.md").result, FileResult::Archived);
    assert_eq!(get_item(&fx, one).deleted_at.as_deref(), Some(NOW));
    assert_eq!(rows(&fx, "transactions"), transactions + 1);
    assert!(operations(&fx, one).contains(&"item_delete".to_string()));

    // The file comes back.
    write(&fx, "tasks/one.md", format!("{FRONT}{ONE}").as_bytes());
    let reports = run(&fx, "tasks", false, false);
    // The item is undeleted, thus the result is `Updated`.
    assert_eq!(report_of(&reports, "one.md").result, FileResult::Updated);
    assert!(
        get_item(&fx, one).deleted_at.is_none(),
        "the item comes back"
    );
    assert!(operations(&fx, one).contains(&"item_undelete".to_string()));
    assert_eq!(all_items(&fx).len(), count);
}

#[test]
fn a_dry_run_gives_the_results_and_writes_nothing() {
    let fx = open();
    write_tree(&fx);
    let reports = run(&fx, "tasks", true, false);
    for path in ["one.md", "sub/two.md"] {
        let report = report_of(&reports, path);
        assert_eq!(report.result, FileResult::Created);
        assert_eq!(report.id, None, "a missing item is not made");
    }
    assert!(all_items(&fx).is_empty());
    for table in [
        "transactions",
        "history",
        "import_keys",
        "blocks",
        "relations",
    ] {
        assert_eq!(rows(&fx, table), 0, "{table}");
    }

    // A dry run on a store with items: the same result, and no change.
    run(&fx, "tasks", false, false);
    let before = all_items(&fx);
    let transactions = rows(&fx, "transactions");
    let id = item_titled(&fx, "One task").id;
    write(
        &fx,
        "tasks/one.md",
        format!("{FRONT}# One\n\nPara A.\n\nPara X.\n").as_bytes(),
    );
    let reports = run(&fx, "tasks", true, false);
    assert_eq!(report_of(&reports, "one.md").result, FileResult::Updated);
    assert_eq!(report_of(&reports, "one.md").id, Some(id.0));
    assert_eq!(
        report_of(&reports, "sub/two.md").result,
        FileResult::Unchanged
    );
    assert_eq!(all_items(&fx), before);
    assert_eq!(page(&fx, id).len(), 4);
    assert_eq!(rows(&fx, "transactions"), transactions);
}

#[test]
fn a_file_that_is_not_utf8_and_a_file_with_a_bad_frontmatter_fail_and_the_others_import() {
    let fx = open();
    write_tree(&fx);
    write(&fx, "tasks/bad.md", b"\xff\xfe\x00bad\n");
    write(
        &fx,
        "tasks/worse.md",
        b"---\nname: [a, b\nphase: 3\n---\nBody.\n",
    );
    let reports = run(&fx, "tasks", false, false);
    let bad = report_of(&reports, "bad.md");
    assert_eq!(bad.result, FileResult::Failed);
    assert_eq!(bad.reason.as_deref(), Some(UNREADABLE_ENCODING));
    let worse = report_of(&reports, "worse.md");
    assert_eq!(worse.result, FileResult::Failed);
    let reason = worse.reason.as_deref().unwrap();
    assert!(
        reason.starts_with("line ") && reason.contains("frontmatter"),
        "{reason}"
    );
    assert_eq!(report_of(&reports, "one.md").result, FileResult::Created);
    assert_eq!(
        report_of(&reports, "sub/two.md").result,
        FileResult::Created
    );
    assert_eq!(all_items(&fx).len(), 2);
    // The failed files are not missing files.
    assert!(
        !reports
            .iter()
            .any(|report| report.result == FileResult::Missing)
    );
}

#[test]
fn two_files_with_one_name_in_two_directories_give_duplicate_key() {
    let mut fx = open();
    write_tree(&fx);
    write(&fx, "tasks/sub/one.md", TWO.as_bytes());
    fx.config.sources[0].markdown.as_mut().unwrap().key = ImportKey::Filename;
    let files = read(&fx, "tasks");
    let keys: Vec<&str> = files.iter().map(|file| file.key.as_str()).collect();
    assert_eq!(keys, ["tasks/one", "tasks/one", "tasks/two"]);
    let reports = run(&fx, "tasks", false, false);
    let second = report_of(&reports, "sub/one.md");
    assert_eq!(second.result, FileResult::Failed);
    assert_eq!(second.reason.as_deref(), Some(DUPLICATE_KEY));
    assert_eq!(report_of(&reports, "one.md").result, FileResult::Created);
    assert_eq!(all_items(&fx).len(), 2, "the files that are valid import");
}

#[test]
fn a_link_gives_a_relation_and_a_broken_link_is_unresolved() {
    let fx = open();
    write_tree(&fx);
    write(
        &fx,
        "tasks/one.md",
        format!(
            "{FRONT}{}\n",
            "# One\n\n[plan](plans/alpha.md) [other](sub/two.md) [broken](nowhere.md)\n"
        )
        .as_bytes(),
    );
    run(&fx, "plans", false, false);
    let reports = run(&fx, "tasks", false, false);
    let one = report_of(&reports, "one.md");
    let id = ItemId(one.id.unwrap());
    let plan = item_titled(&fx, "Alpha").id;
    let two = item_titled(&fx, "Two").id;
    assert_eq!(
        relations_of(&fx, id)
            .iter()
            .map(|(type_, other)| (type_.as_str(), *other))
            .collect::<Vec<_>>(),
        [("has-plan", plan.0), ("see-also", two.0)]
    );
    assert_eq!(
        one.unresolved_links,
        [UnresolvedLink {
            item: id.0,
            target: "nowhere.md".to_string(),
        }],
        "{one:?}"
    );
    // The link stays text in the block.
    assert!(page(&fx, id)[1].markdown.contains("[plan](plans/alpha.md)"));
    assert_eq!(
        operations(&fx, id)
            .iter()
            .filter(|op| *op == "relation_add")
            .count(),
        2
    );
    let relation_rows = rows(&fx, "relations");

    // The second run adds no second relation.
    let reports = run(&fx, "tasks", false, false);
    assert_eq!(report_of(&reports, "one.md").result, FileResult::Unchanged);
    assert_eq!(
        report_of(&reports, "one.md").unresolved_links.len(),
        1,
        "the broken link is still unresolved"
    );
    assert_eq!(rows(&fx, "relations"), relation_rows);
    assert_eq!(relations_of(&fx, id).len(), 2);
}

#[test]
fn the_directory_of_nazarick_and_the_excluded_files_are_not_files_of_the_source() {
    let mut fx = open();
    write_tree(&fx);
    write(&fx, "tasks/_nazarick/x.md", TWO.as_bytes());
    write(&fx, "tasks/notes.txt", b"not markdown\n");
    write(&fx, "tasks/sub/draft.md", TWO.as_bytes());
    fx.config.sources[0].exclude.push("**/draft.md".to_string());
    let paths: Vec<String> = read(&fx, "tasks")
        .into_iter()
        .map(|file| file.path)
        .collect();
    assert_eq!(paths, ["one.md", "sub/two.md"]);
    let reports = run(&fx, "tasks", false, false);
    assert_eq!(reports.len(), 2);
}

#[test]
fn a_new_item_gets_a_free_slug_in_its_project() {
    let fx = open();
    write_tree(&fx);
    // The same name in another project: the slug is free in that scope.
    write(
        &fx,
        "tasks/other.md",
        b"---\nname: One task\nproject: sample_app\n---\nOther body.\n",
    );
    // The same name in the same project: the slug gets a suffix.
    write(&fx, "tasks/same.md", format!("{FRONT}{ONE}").as_bytes());
    let reports = run(&fx, "tasks", false, false);
    for path in ["one.md", "other.md", "same.md"] {
        assert_eq!(report_of(&reports, path).result, FileResult::Created);
    }
    let of = |title: &str, project: &str| {
        all_items(&fx)
            .into_iter()
            .find(|item| {
                item.title == title
                    && item.project.as_deref() == Some(project)
                    && item.source.as_deref() == Some("tasks")
            })
            .unwrap_or_else(|| panic!("no item {title} in {project}"))
    };
    assert_eq!(of("One task", "nazarick").slug, "one-task");
    assert_eq!(of("One task", "sample_app").slug, "one-task");
    assert_eq!(of("One task", "nazarick").id, ItemId(1));
    let same: Vec<i64> = all_items(&fx)
        .iter()
        .filter(|item| item.slug == "one-task-2")
        .map(|item| item.id.0)
        .collect();
    assert_eq!(same.len(), 1, "one item has the slug with the suffix");
}

#[test]
fn an_update_that_moves_an_item_to_a_project_where_its_slug_is_taken_fails() {
    let fx = open();
    write_tree(&fx);
    write(
        &fx,
        "tasks/other.md",
        b"---\nname: One task\nproject: sample_app\n---\nOther body.\n",
    );
    run(&fx, "tasks", false, false);
    let one = item_titled_in(&fx, "One task", "nazarick");
    let before = get_item(&fx, one);

    // The file moves the item to `sample_app`, where another item has the slug `one-task`.
    write(
        &fx,
        "tasks/one.md",
        b"---\nname: One task\nproject: sample_app\nowner: Alice\n---\n# One\n\nPara A.\n\nPara B.\n\nPara C.\n",
    );

    // A dry run says that the file fails.
    let reports = run(&fx, "tasks", true, false);
    let failed = report_of(&reports, "one.md");
    assert_eq!(failed.result, FileResult::Failed);
    assert_eq!(
        failed.reason.as_deref(),
        Some("the slug `one-task` is on another item")
    );
    assert_eq!(get_item(&fx, one), before);

    // The run fails the file: the item does not change, and the other files go on.
    write(
        &fx,
        "tasks/sub/two.md",
        b"---\nname: Two changed\nproject: nazarick\n---\nSecond task.\n",
    );
    let history = rows(&fx, "history");
    let reports = run(&fx, "tasks", false, false);
    let failed = report_of(&reports, "one.md");
    assert_eq!(failed.result, FileResult::Failed);
    assert_eq!(
        failed.reason.as_deref(),
        Some("the slug `one-task` is on another item")
    );
    assert_eq!(get_item(&fx, one), before);
    assert_eq!(item_titled(&fx, "Two changed").version, 2);
    // One entry `set_title` for `sub/two.md`, and none for `one.md`.
    assert_eq!(rows(&fx, "history"), history + 1);

    // The file comes back to its project: the item is `Unchanged` again.
    write(&fx, "tasks/one.md", format!("{FRONT}{ONE}").as_bytes());
    let reports = run(&fx, "tasks", false, false);
    assert_eq!(report_of(&reports, "one.md").result, FileResult::Unchanged);
}

/// The item with the title `title` in the project `project`.
fn item_titled_in(fx: &Fixture, title: &str, project: &str) -> ItemId {
    all_items(fx)
        .into_iter()
        .find(|item| item.title == title && item.project.as_deref() == Some(project))
        .unwrap_or_else(|| panic!("no item titled {title} in {project}"))
        .id
}

#[test]
fn the_same_title_in_two_files_gives_a_slug_with_a_suffix() {
    let fx = open();
    write_tree(&fx);
    write(&fx, "tasks/same.md", format!("{FRONT}{ONE}").as_bytes());
    run(&fx, "tasks", false, false);
    let mut slugs: Vec<String> = all_items(&fx).into_iter().map(|item| item.slug).collect();
    slugs.sort();
    assert!(slugs.contains(&"one-task".to_string()), "{slugs:?}");
    assert!(slugs.contains(&"one-task-2".to_string()), "{slugs:?}");
}
