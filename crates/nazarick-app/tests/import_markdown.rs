//! The integration tests of the import of a `markdown` source (step 6b): the rows of the plan
//! of phase 6, through `UseCases::import`. Each test copies the fixture tree
//! `tests/fixtures/markdown` into a directory of `tempfile::tempdir` and writes only there.
//!
//! The three sources `plans`, `tasks` and `memory` have the same path: the root of the copy.
//! Their globs select the files. Thus a link `../plans/alpha.md` of a task resolves to the
//! path `plans/alpha.md` of the plan, and the `exclude` of `notes/**` applies to each source.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::MockClock;
use nazarick_app::caller::Caller;
use nazarick_app::dto::{GetItemRequest, ItemFormat, ListItemsRequest, Sort, StatusFilter};
use nazarick_app::use_cases::UseCases;
use nazarick_core::config::{
    Config, FieldConfig, FieldFrom, ImportKey, KindConfig, LinksRule, MarkdownSource,
    ProjectConfig, SourceConfig, SourceFormat, StatusGlob, StatusRule, TitleRule,
};
use nazarick_core::model::{Block, BlockKind, FieldType, Gap, Item, ItemId, Kind, Origin, Status};
use nazarick_store::error_map::SqlResultExt;
use nazarick_store::ids;
use nazarick_store::repo::gates;
use nazarick_store::repo::history;
use nazarick_store::repo::identities::HUMAN_ID;
use nazarick_store::repo::{blocks, import_keys, items, relations};
use nazarick_transfer::import_full::ImportOptions;
use nazarick_transfer::import_markdown::UNREADABLE_ENCODING;
use nazarick_transfer::report::{FileResult, ImportReport, ReportFile, UnresolvedLink};

/// The time of the start of each test.
const T0: &str = common::T0;

/// The label of the gate of the test of the protected blocks.
const GATE: &str = "gate-beta";

/// The files of the tree that the three sources import, in the order of the sources.
const FILES: [&str; 9] = [
    "plans/alpha.md",
    "plans/beta.md",
    "plans/gamma.md",
    "tasks/one.md",
    "tasks/sub/four.md",
    "tasks/three.md",
    "tasks/two.md",
    "memory/conventions.md",
    "memory/guide.md",
];

/// The directory of the fixture tree.
fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/markdown")
}

/// Copies the tree `from` into the new directory `to`, with its empty directories.
fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir(to).expect("the directory of the copy");
    let mut entries: Vec<_> = std::fs::read_dir(from)
        .expect("a directory")
        .collect::<Result<_, _>>()
        .expect("an entry");
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let target = to.join(entry.file_name());
        if entry.file_type().expect("a type").is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("the copy of a file");
        }
    }
}

/// The custom fields of the kind `memory` for the tests.
fn memory_fields() -> Vec<FieldConfig> {
    [
        ("owner", FieldType::Text),
        ("area", FieldType::Text),
        ("reviewer", FieldType::Text),
        ("points", FieldType::Integer),
    ]
    .into_iter()
    .map(|(name, type_)| FieldConfig {
        name: name.to_string(),
        type_,
        required: false,
    })
    .collect()
}

/// The fields of the source `memory`: each one comes from the frontmatter key of its name,
/// or from the row of a table that has the key as its label.
fn memory_from() -> BTreeMap<String, FieldFrom> {
    ["owner", "area", "reviewer", "points"]
        .into_iter()
        .map(|name| {
            (
                name.to_string(),
                FieldFrom {
                    from: name.to_string(),
                },
            )
        })
        .collect()
}

/// A `markdown` source with its path at the root of the copy, the glob `glob`, the key
/// `path`, and the rules `rules`.
fn source(
    name: &str,
    kind: Kind,
    glob: &str,
    links: LinksRule,
    status: StatusRule,
) -> SourceConfig {
    SourceConfig {
        name: name.to_string(),
        format: SourceFormat::Markdown,
        path: PathBuf::new(),
        glob: glob.to_string(),
        exclude: vec!["notes/**".to_string()],
        markdown: Some(MarkdownSource {
            kind,
            key: ImportKey::Path,
            title: TitleRule::FirstH1,
            project: nazarick_core::config::ProjectRule::None,
            status,
            fields: BTreeMap::new(),
            links,
            archive_missing: false,
        }),
    }
}

/// The config of the tests: the three sources `plans` (kind `plan`), `tasks` (kind `task`,
/// the links are relations) and `memory` (kind `memory`), on the directory `root`. The data
/// directory is `root/data`.
fn markdown_config(root: &Path) -> Config {
    let mut config = Config::default();
    config.projects.insert(
        "nazarick".to_string(),
        ProjectConfig {
            trunk: "main".to_string(),
            workspaces: Vec::new(),
            ..ProjectConfig::default()
        },
    );
    config.kinds.insert(
        Kind::Memory,
        KindConfig {
            fields: memory_fields(),
            statuses: Vec::new(),
        },
    );

    let mut plans = source(
        "plans",
        Kind::Plan,
        "plans/**",
        LinksRule::None,
        StatusRule::ByGlob(vec![StatusGlob {
            glob: "plans/archive/**".to_string(),
            status: Status("Archived".to_string()),
        }]),
    );
    plans.markdown.as_mut().expect("the rules").fields.insert(
        "phase".to_string(),
        FieldFrom {
            from: "phase".to_string(),
        },
    );

    let mut memory = source(
        "memory",
        Kind::Memory,
        "memory/**",
        LinksRule::None,
        StatusRule::FromField("status".to_string()),
    );
    {
        let rules = memory.markdown.as_mut().expect("the rules");
        rules.title = TitleRule::FromField("title".to_string());
        rules.fields = memory_from();
    }

    let mut sources = vec![
        plans,
        source(
            "tasks",
            Kind::Task,
            "tasks/**",
            LinksRule::Relations,
            StatusRule::Default,
        ),
        memory,
    ];
    for source in &mut sources {
        source.path = root.to_path_buf();
    }
    config.sources = sources;
    config.with_data_dir(root.join("data"))
}

/// The use cases on a new database in `dir/store`, with the config `config` and the clock
/// `clock`.
fn open_at(dir: &Path, config: Config, clock: Arc<MockClock>) -> UseCases {
    UseCases::open(&dir.join("store/nazarick.db"), "ada", None, config, clock)
        .expect("the use cases open")
}

/// A copy of the fixture tree in a temporary directory, with the use cases of its config.
struct Tree {
    /// The temporary directory.
    dir: tempfile::TempDir,

    root: PathBuf,
    /// The clock of the use cases.
    clock: Arc<MockClock>,
    /// The use cases.
    cases: UseCases,
}

/// A copy of the fixture tree with its use cases.
fn tree() -> Tree {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let root = dir.path().join("tree");
    copy_tree(&fixture(), &root);
    let clock = Arc::new(MockClock::at(T0));
    let cases = open_at(dir.path(), markdown_config(&root), clock.clone());
    Tree {
        dir,
        root,
        clock,
        cases,
    }
}

impl Tree {
    /// The path of the file `relative` below the copy.
    fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    /// Writes `text` in the file `relative` below the copy.
    fn write(&self, relative: &str, text: &str) {
        std::fs::write(self.path(relative), text).expect("the file is written");
    }

    /// The use cases of the same database and the same sources, with the config that
    /// `change` makes from the config of the tree. The clock is the clock of the tree.
    fn reopen(&self, change: impl FnOnce(&mut Config)) -> UseCases {
        let mut config = markdown_config(&self.root);
        change(&mut config);
        open_at(self.dir.path(), config, self.clock.clone())
    }
}

/// Runs the import of the source `name`.
fn run(cases: &UseCases, name: &str) -> ImportReport {
    cases
        .import(name, ImportOptions::default())
        .expect("the import")
}

/// Runs a dry run of the import of the source `name`.
fn dry_run(cases: &UseCases, name: &str) -> ImportReport {
    cases
        .import(
            name,
            ImportOptions {
                dry_run: true,
                ..ImportOptions::default()
            },
        )
        .expect("the dry run")
}

/// The row of the report for the file `path`.
fn row<'a>(report: &'a ImportReport, path: &str) -> &'a ReportFile {
    report
        .files
        .iter()
        .find(|file| file.path == Path::new(path))
        .unwrap_or_else(|| panic!("the report has no file {path}: {:?}", report.files))
}

/// The paths of the files of the report.
fn paths(report: &ImportReport) -> Vec<String> {
    report
        .files
        .iter()
        .map(|file| file.path.display().to_string())
        .collect()
}

/// The item of the kind `kind` with the slug `slug`, in the scope of the items that have
/// no project.
fn item(cases: &UseCases, kind: Kind, slug: &str) -> Item {
    let found = cases
        .store
        .read(|conn| items::get_by_slug(conn, slug, None))
        .expect("the read");
    found
        .filter(|item| item.kind == kind)
        .unwrap_or_else(|| panic!("no {} has the slug {slug}", kind.as_str()))
}

/// The item `id` as the database has it.
fn stored(cases: &UseCases, id: ItemId) -> Item {
    cases
        .store
        .read(|conn| items::get(conn, id))
        .expect("the read")
        .expect("the item")
}

/// The blocks of the page of the item `id`.
fn page(cases: &UseCases, id: ItemId) -> Vec<Block> {
    cases
        .store
        .read(|conn| blocks::list(conn, id))
        .expect("the read")
}

/// The Markdown of the blocks of the page of the item `id`.
fn markdowns(cases: &UseCases, id: ItemId) -> Vec<String> {
    page(cases, id)
        .into_iter()
        .map(|block| block.markdown)
        .collect()
}

/// The operations of the history of the item `id`, in the order of the history.
fn operations(cases: &UseCases, id: ItemId) -> Vec<String> {
    cases
        .store
        .read(|conn| history::for_item(conn, id))
        .expect("the read")
        .into_iter()
        .map(|entry| entry.operation)
        .collect()
}

/// The relations that start at the item `id`: the type and the id of the target.
fn outgoing(cases: &UseCases, id: ItemId) -> Vec<(String, i64)> {
    cases
        .store
        .read(|conn| relations::outgoing(conn, id))
        .expect("the read")
        .into_iter()
        .map(|relation| (relation.type_.as_str().to_string(), relation.to.0))
        .collect()
}

/// The rows of the table `table`.
fn count(cases: &UseCases, table: &str) -> i64 {
    cases
        .store
        .read(|conn| {
            conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .internal()
        })
        .expect("the read")
}

/// A request of the list of the items of the kind `kind`.
fn listing(kind: Kind) -> ListItemsRequest {
    ListItemsRequest {
        kind,
        project: None,
        status: StatusFilter::default(),
        tags: None,
        related_to: None,
        limit: None,
        min_tokens: None,
        sort: Sort::default(),
    }
}

/// The number of the items of the kind `kind` that the list gives.
fn listed(cases: &UseCases, kind: Kind) -> usize {
    cases
        .list_items(&Caller::HUMAN, listing(kind))
        .expect("the list")
        .items
        .len()
}

/// Asserts that the first run of the three sources makes the items of the tree, and gives
/// the report.
fn first_run(cases: &UseCases) -> Vec<ImportReport> {
    ["plans", "tasks", "memory"]
        .into_iter()
        .map(|name| run(cases, name))
        .collect()
}

#[test]
fn acceptance_criterion_7_the_first_run_makes_the_items_and_the_second_run_changes_nothing() {
    let tree = tree();
    let reports = first_run(&tree.cases);

    // One item for each file: 3 plans, 4 tasks, 2 memories.
    for (report, name, kind, len) in [
        (&reports[0], "plans", Kind::Plan, 3),
        (&reports[1], "tasks", Kind::Task, 4),
        (&reports[2], "memory", Kind::Memory, 2),
    ] {
        assert_eq!(report.source, name);
        assert_eq!(report.format, "markdown");
        assert_eq!(report.files.len(), len, "{name}: {:?}", paths(report));
        assert_eq!(report.counts.created, len, "{name}");
        assert_eq!(listed(&tree.cases, kind), len, "{name}");
        for file in &report.files {
            assert_eq!(file.result, FileResult::Created, "{file:?}");
            assert!(file.reason.is_none(), "{file:?}");
            // The file gives one item of the kind of the source, from this source.
            let id = ItemId(file.id.expect("the id of the item"));
            let item = stored(&tree.cases, id);
            assert_eq!(item.kind, kind, "{file:?}");
            assert_eq!(item.source.as_deref(), Some(name), "{file:?}");
            assert_eq!(item.version, 1, "{file:?}");
            assert!(!page(&tree.cases, id).is_empty(), "{file:?}");
        }
    }
    let total: usize = [Kind::Plan, Kind::Task, Kind::Memory]
        .iter()
        .map(|kind| listed(&tree.cases, *kind))
        .sum();
    assert_eq!(total, 9);
    assert_eq!(count(&tree.cases, "import_keys"), 9);
    assert_eq!(
        reports.iter().flat_map(paths).collect::<Vec<_>>(),
        FILES,
        "the files are in the order of the sources and of the paths"
    );

    // The second run gives `unchanged` for each file, and the count is the same.
    let history = count(&tree.cases, "history");
    let relations = count(&tree.cases, "relations");
    for name in ["plans", "tasks", "memory"] {
        let again = run(&tree.cases, name);
        assert_eq!(again.counts.created, 0, "{name}");
        assert_eq!(again.counts.updated, 0, "{name}");
        assert_eq!(again.counts.failed, 0, "{name}");
        assert_eq!(again.counts.archived, 0, "{name}");
        assert_eq!(again.counts.unchanged, again.files.len(), "{name}");
        for file in &again.files {
            assert_eq!(file.result, FileResult::Unchanged, "{name}: {file:?}");
        }
        assert!(!again.has_failures());
    }
    let again_total = [Kind::Plan, Kind::Task, Kind::Memory]
        .iter()
        .map(|kind| listed(&tree.cases, *kind))
        .sum::<usize>();
    assert_eq!(again_total, total);
    assert_eq!(count(&tree.cases, "history"), history);
    assert_eq!(count(&tree.cases, "relations"), relations);
}

#[test]
fn a_dry_run_gives_the_report_of_the_real_run_and_writes_nothing() {
    let tree = tree();
    for name in ["plans", "tasks", "memory"] {
        let report = dry_run(&tree.cases, name);
        let real = run(&tree.cases, name);
        assert_eq!(paths(&report), paths(&real), "{name}");
        for (dry, real) in report.files.iter().zip(&real.files) {
            // A dry run makes no item, thus a file that makes an item has no id, and its
            // unresolved links have the item 0: the item does not exist yet. The rest of
            // the row is the row of the real run. The dry run on a store that has the
            // items gives the same report (see below).
            if dry.id.is_none() && real.id.is_some() {
                let mut expected = real.clone();
                expected.id = None;
                for link in &mut expected.unresolved_links {
                    link.item = 0;
                }
                assert_eq!(dry, &expected, "{name}: {dry:?}");
            } else {
                assert_eq!(dry, real, "{name}: {dry:?}");
            }
        }
        assert_eq!(report.counts, real.counts, "{name}");
        assert!(report.dry_run);
        assert!(!real.dry_run);
    }

    // The store has the items. One file changes, one file is gone, one file is not valid.
    tree.write(
        "plans/beta.md",
        "# Beta\n\nThe second plan changed.\n\nThe last paragraph stays.\n",
    );
    std::fs::remove_file(tree.path("tasks/two.md")).expect("the file is gone");
    std::fs::write(tree.path("tasks/bad.md"), b"# Bad\n\n\xff\xfe not text.\n")
        .expect("the file is written");
    for name in ["plans", "tasks", "memory"] {
        let report = dry_run(&tree.cases, name);
        let real = run(&tree.cases, name);
        assert_eq!(paths(&report), paths(&real), "{name}");
        for (dry, real) in report.files.iter().zip(&real.files) {
            assert_eq!(dry, real, "{name}: {dry:?}");
        }
        assert_eq!(report.counts, real.counts, "{name}");
    }
    // The real run saw the same thing as the dry run: the broken link and the link to the
    // file that is gone are unresolved.
    let mut targets: Vec<String> = row(&run(&tree.cases, "tasks"), "tasks/one.md")
        .unresolved_links
        .iter()
        .map(|link| link.target.clone())
        .collect();
    targets.sort();
    assert_eq!(targets, ["plans/nowhere.md", "tasks/two.md"]);
}

#[test]
fn a_dry_run_makes_no_item_and_no_snapshot() {
    let tree = tree();
    for name in ["plans", "tasks", "memory"] {
        let report = dry_run(&tree.cases, name);
        assert!(report.dry_run);
        assert_eq!(report.snapshot, None, "{name}");
        assert_eq!(report.counts.created, report.files.len(), "{name}");
        for file in &report.files {
            assert_eq!(file.id, None, "a dry run makes no id: {file:?}");
        }
    }
    assert!(!tree.cases.current().config.snapshot_dir().exists());
    for kind in [Kind::Plan, Kind::Task, Kind::Memory] {
        assert_eq!(listed(&tree.cases, kind), 0);
    }
    assert_eq!(count(&tree.cases, "items"), 0);
    assert_eq!(count(&tree.cases, "import_keys"), 0);
    assert_eq!(count(&tree.cases, "transactions"), 0);

    // The real run after the dry run makes each item.
    assert_eq!(run(&tree.cases, "plans").counts.created, 3);
}

#[test]
fn an_import_makes_a_snapshot_with_the_reason_import() {
    let tree = tree();
    let report = run(&tree.cases, "plans");
    let path = report.snapshot.clone().expect("the snapshot of the import");
    assert!(path.is_file(), "{}", path.display());
    assert_eq!(
        path.parent().expect("a directory"),
        tree.cases.current().config.snapshot_dir()
    );

    let snapshots =
        nazarick_store::snapshot::list_snapshots(tree.cases.current().config.snapshot_dir())
            .expect("the list of the snapshots");
    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].reason, "import");
    assert_eq!(snapshots[0].path, path);
}

#[cfg(unix)]
#[test]
fn an_import_whose_snapshot_fails_does_not_start() {
    use std::os::unix::fs::PermissionsExt;

    let tree = tree();
    // The directory of the snapshots is below a directory with the mode `0500`.
    let locked = tree.dir.path().join("locked");
    std::fs::create_dir(&locked).expect("a directory");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).expect("the mode");
    // Skip the rest when the user can write in the directory (the user is root).
    if std::fs::File::create(locked.join("probe")).is_ok() {
        return;
    }
    let cases = tree.reopen(|config| config.snapshots.dir = locked.join("snapshots"));

    let error = cases
        .import("plans", ImportOptions::default())
        .expect_err("the snapshot fails");
    assert_eq!(error.code, nazarick_core::error::ErrorCode::Internal);
    assert!(error.message.contains("snapshot"), "{}", error.message);
    // The import does not start: no item, no import key, no history.
    assert_eq!(count(&cases, "items"), 0);
    assert_eq!(count(&cases, "import_keys"), 0);
    assert_eq!(count(&cases, "history"), 0);

    // A dry run needs no snapshot, thus it runs.
    assert_eq!(dry_run(&cases, "plans").counts.created, 3);
    assert_eq!(count(&cases, "items"), 0);
}

#[test]
fn a_re_import_updates_the_blocks_the_version_and_the_history() {
    let tree = tree();
    run(&tree.cases, "plans");
    let id = item(&tree.cases, Kind::Plan, "alpha").id;
    let before = page(&tree.cases, id);
    // The heading and the four paragraphs.
    assert_eq!(
        markdowns(&tree.cases, id),
        [
            "# Alpha",
            "The first plan.",
            "It explains the goal.",
            "It lists the risks.",
            "It ends with the steps.",
        ]
    );
    assert_eq!(stored(&tree.cases, id).version, 1);

    // One changed paragraph, one inserted paragraph, one removed paragraph.
    tree.write(
        "plans/alpha.md",
        "---\nphase: 1\n---\n# Alpha\n\nThe first plan, changed.\n\nIt explains the goal.\n\n\
         It ends with the steps.\n\nA new paragraph at the end.\n",
    );
    tree.clock.set(common::T1);
    let report = run(&tree.cases, "plans");
    let file = row(&report, "plans/alpha.md");
    assert_eq!(file.result, FileResult::Updated);
    assert_eq!(file.id, Some(id.0));
    assert_eq!(row(&report, "plans/beta.md").result, FileResult::Unchanged);
    assert_eq!(report.counts.updated, 1);

    // The blocks agree with the file.
    let after = page(&tree.cases, id);
    assert_eq!(
        markdowns(&tree.cases, id),
        [
            "# Alpha",
            "The first plan, changed.",
            "It explains the goal.",
            "It ends with the steps.",
            "A new paragraph at the end.",
        ]
    );
    // The heading and the blocks that stay keep their id, and the replaced block keeps its
    // id. The removed block is gone.
    assert_eq!(after[0].id, before[0].id);
    assert_eq!(after[1].id, before[1].id);
    assert_eq!(after[2].id, before[2].id);
    assert_eq!(after[3].id, before[4].id);
    assert!(
        after.iter().all(|block| block.id != before[3].id),
        "the removed block is gone"
    );

    // Version 2, and one history entry for each change.
    let item = stored(&tree.cases, id);
    assert_eq!(item.version, 2);
    assert_eq!(item.updated_at, common::T1);
    // The history is the newest entry first: five blocks at the creation, then one entry
    // for each change.
    let mut expected = [
        "item_create",
        "block_insert",
        "block_insert",
        "block_insert",
        "block_insert",
        "block_insert",
        "block_replace",
        "block_delete",
        "block_insert",
    ];
    expected.reverse();
    assert_eq!(operations(&tree.cases, id), expected);
}

#[test]
fn a_gated_block_and_a_block_of_an_agent_stay_at_the_end_of_the_page() {
    let tree = tree();
    run(&tree.cases, "plans");
    let id = item(&tree.cases, Kind::Plan, "beta").id;
    let now = tree.cases.now();
    let agent = Origin::Agent {
        name: "bot".to_string(),
        workspace: "ws".to_string(),
        branch: "main".to_string(),
    };
    let gate = tree
        .cases
        .store
        .write(HUMAN_ID, |tx, _log| {
            let gate = gates::insert(tx, GATE, nazarick_core::model::GateState::Open, &now)?;
            blocks::insert(
                tx,
                blocks::NewBlock {
                    id: ids::next_block_id(tx)?,
                    item_id: id,
                    position: 3,
                    kind: BlockKind::Paragraph,
                    gap_before: Gap::Newline,
                    markdown: "The gated note.".to_string(),
                    gate_id: Some(gate.id),
                    origin: Origin::Human,
                    now: now.clone(),
                },
            )?;
            // The page has the heading and two paragraphs: the blocks go after them.
            blocks::insert(
                tx,
                blocks::NewBlock {
                    id: ids::next_block_id(tx)?,
                    item_id: id,
                    position: 4,
                    kind: BlockKind::Paragraph,
                    gap_before: Gap::Newline,
                    markdown: "The note of the agent.".to_string(),
                    gate_id: None,
                    origin: agent.clone(),
                    now: now.clone(),
                },
            )?;
            Ok(gate)
        })
        .expect("the blocks of the test");
    assert!(page(&tree.cases, id)[3].gate.as_deref() == Some(GATE));

    // The file changes: one paragraph.
    tree.write(
        "plans/beta.md",
        "# Beta\n\nThe second plan has two paragraphs, and the first one changed.\n\n\
         The last paragraph stays.\n",
    );
    let report = run(&tree.cases, "plans");
    assert_eq!(row(&report, "plans/beta.md").result, FileResult::Updated);

    // The 2 blocks are in the item, after the blocks of the file, with their gate and
    // their origin.
    let page = page(&tree.cases, id);
    assert_eq!(page.len(), 5, "{page:?}");
    assert_eq!(
        page.iter()
            .map(|block| block.position)
            .collect::<Vec<i64>>(),
        [0, 1, 2, 3, 4]
    );
    assert_eq!(
        page[..3]
            .iter()
            .map(|block| block.markdown.as_str())
            .collect::<Vec<_>>(),
        [
            "# Beta",
            "The second plan has two paragraphs, and the first one changed.",
            "The last paragraph stays."
        ]
    );
    assert!(page[..3].iter().all(|block| block.gate.is_none()));
    assert_eq!(page[3].gate.as_deref(), Some(GATE));
    assert_eq!(page[3].origin, Origin::Human);
    assert_eq!(page[3].markdown, "The gated note.");
    assert_eq!(page[4].origin, agent);
    assert_eq!(page[4].markdown, "The note of the agent.");
    assert_eq!(page[3].gap_before, Gap::Blank);
    assert!(gate.label == GATE);

    // The page renders with the 2 blocks at the end.
    let answer = tree
        .cases
        .get_item(
            &Caller::HUMAN,
            GetItemRequest {
                item: id.0.to_string(),
                format: ItemFormat::Markdown,
                history: false,
                project: None,
            },
        )
        .expect("the page");
    let nazarick_app::dto::GetItemResponse::Markdown { markdown, .. } = answer else {
        panic!("the answer is the Markdown of the page");
    };
    let file_end = markdown
        .find("The last paragraph stays")
        .expect("the last paragraph of the file");
    let gated_at = markdown.find("The gated note").expect("the gated block");
    let agent_at = markdown
        .find("The note of the agent")
        .expect("block of the agent");
    assert!(file_end < gated_at && gated_at < agent_at, "{markdown}");
}

#[test]
fn the_links_of_the_tasks_give_relations_and_the_broken_link_is_unresolved() {
    let tree = tree();
    let plans = run(&tree.cases, "plans");
    assert!(
        plans
            .files
            .iter()
            .all(|file| file.unresolved_links.is_empty()),
        "the plans have `links: none`"
    );
    let report = run(&tree.cases, "tasks");
    let one = row(&report, "tasks/one.md");
    let id = ItemId(one.id.expect("the item of the file"));
    let alpha = item(&tree.cases, Kind::Plan, "alpha").id;
    let two = item(&tree.cases, Kind::Task, "two").id;

    // A link to a plan gives `has-plan`; a link to a task gives `see-also`.
    assert_eq!(
        outgoing(&tree.cases, id),
        [
            ("has-plan".to_string(), alpha.0),
            ("see-also".to_string(), two.0)
        ]
    );
    for other in ["two", "three", "four"] {
        assert!(
            outgoing(&tree.cases, item(&tree.cases, Kind::Task, other).id).is_empty(),
            "{other}"
        );
    }
    // The broken link is in `unresolved_links`.
    assert_eq!(
        one.unresolved_links,
        [UnresolvedLink {
            item: id.0,
            target: "plans/nowhere.md".to_string(),
        }]
    );
    // The links stay text in the block.
    let body = |at: usize| page(&tree.cases, id)[at].markdown.clone();
    assert!(
        body(1).contains("[Alpha](../plans/alpha.md)"),
        "{}",
        body(1)
    );
    assert!(
        body(2).contains("[not here](../plans/nowhere.md)"),
        "{}",
        body(2)
    );
    assert!(
        body(2).contains("[the site](https://example.com/docs)"),
        "{}",
        body(2)
    );
    let relation_rows = count(&tree.cases, "relations");

    // The second run adds no second relation.
    let again = run(&tree.cases, "tasks");
    assert_eq!(row(&again, "tasks/one.md").result, FileResult::Unchanged);
    assert_eq!(
        row(&again, "tasks/one.md").unresolved_links,
        one.unresolved_links,
        "the broken link is still unresolved"
    );
    assert_eq!(count(&tree.cases, "relations"), relation_rows);
    assert_eq!(outgoing(&tree.cases, id).len(), 2);
    assert_eq!(
        operations(&tree.cases, id)
            .iter()
            .filter(|op| *op == "relation_add")
            .count(),
        2
    );
}

#[test]
fn the_fields_come_from_the_frontmatter_and_from_the_table() {
    let tree = tree();
    let report = run(&tree.cases, "memory");
    let conventions = item(&tree.cases, Kind::Memory, "conventions");
    // The frontmatter wins over the table for `owner`; the other values come from the table.
    assert_eq!(conventions.fields["owner"], serde_json::json!("ada"));
    assert_eq!(conventions.fields["area"], serde_json::json!("storage"));
    assert_eq!(conventions.fields["reviewer"], serde_json::json!("grace"));
    assert_eq!(conventions.fields["points"], serde_json::json!(3));
    assert_eq!(conventions.title, "Conventions");
    assert_eq!(conventions.status, Status("Active".to_string()));

    let guide = item(&tree.cases, Kind::Memory, "guide");
    assert_eq!(guide.fields["area"], serde_json::json!("search"));
    assert!(guide.fields.get("reviewer").is_none());
    assert!(guide.fields.get("owner").is_none());
    // The status `Later` is not a status of the kind: the default, with a note. The labels
    // that the file does not have give a note each.
    assert_eq!(guide.status, Status("Active".to_string()));
    let notes = |path: &str| -> Vec<(String, String)> {
        row(&report, path)
            .notes
            .iter()
            .map(|note| (note.code.clone(), note.detail.clone()))
            .collect()
    };
    assert_eq!(
        notes("memory/guide.md"),
        [
            (
                "unknown_status".to_string(),
                "the status `Later` is not a status of a memory".to_string()
            ),
            (
                "field_missing".to_string(),
                "`owner`: the file has no key `owner`".to_string()
            ),
            (
                "field_missing".to_string(),
                "`points`: the file has no key `points`".to_string()
            ),
            (
                "field_missing".to_string(),
                "`reviewer`: the file has no key `reviewer`".to_string()
            ),
        ]
    );
    assert!(
        notes("memory/conventions.md").is_empty(),
        "{:?}",
        notes("memory/conventions.md")
    );

    // The plan has its field from the frontmatter.
    run(&tree.cases, "plans");
    let alpha = item(&tree.cases, Kind::Plan, "alpha");
    assert_eq!(alpha.fields["phase"], serde_json::json!(1));

    // A second run with a changed field gives `updated` and a history entry `set_fields`.
    std::fs::write(
        tree.path("memory/guide.md"),
        "---\ntitle: Guide\nstatus: Later\n---\n# Guide\n\nA short guide.\n\n\
         | Field | Value  |\n| ----- | ------ |\n| area  | ranking |\n",
    )
    .expect("the file is written");
    tree.clock.set(common::T1);
    let again = run(&tree.cases, "memory");
    assert_eq!(row(&again, "memory/guide.md").result, FileResult::Updated);
    assert_eq!(
        row(&again, "memory/conventions.md").result,
        FileResult::Unchanged
    );
    let guide = stored(&tree.cases, guide.id);
    assert_eq!(guide.fields["area"], serde_json::json!("ranking"));
    assert_eq!(guide.version, 2);
    let operations = operations(&tree.cases, guide.id);
    assert_eq!(
        operations.iter().filter(|op| *op == "set_fields").count(),
        1,
        "{operations:?}"
    );
}

#[test]
fn a_file_that_moves_to_the_archive_gets_the_status_of_the_glob() {
    let tree = tree();
    let report = run(&tree.cases, "plans");
    let gamma = row(&report, "plans/gamma.md");
    let id = ItemId(gamma.id.expect("the item"));
    assert_eq!(stored(&tree.cases, id).status, Status("Draft".to_string()));
    assert_eq!(stored(&tree.cases, id).source.as_deref(), Some("plans"));

    // The file moves to `archive/`. The directory is not in the fixtures: git keeps no empty
    // directory, thus the test makes it.
    std::fs::create_dir_all(tree.path("plans/archive")).expect("the directory of the archive");
    std::fs::rename(
        tree.path("plans/gamma.md"),
        tree.path("plans/archive/gamma.md"),
    )
    .expect("the file moves");
    let report = run(&tree.cases, "plans");
    assert_eq!(
        row(&report, "plans/archive/gamma.md").result,
        FileResult::Created
    );
    let archived = ItemId(row(&report, "plans/archive/gamma.md").id.expect("the item"));
    assert_eq!(
        stored(&tree.cases, archived).status,
        Status("Archived".to_string())
    );
    // The file at the old path is gone: the item stays, and the result is `missing`.
    assert_eq!(row(&report, "plans/gamma.md").result, FileResult::Missing);
    assert_eq!(row(&report, "plans/gamma.md").id, Some(id.0));
    assert!(stored(&tree.cases, id).deleted_at.is_none());
    assert!(!report.has_failures(), "`missing` is not a failure");
}

#[test]
fn a_file_that_is_gone_is_missing_or_archived_and_the_item_comes_back() {
    let tree = tree();
    run(&tree.cases, "tasks");
    let two = item(&tree.cases, Kind::Task, "two").id;
    let items_before = count(&tree.cases, "items");

    // `archive-missing: false`: the result is `missing` and the item stays.
    std::fs::remove_file(tree.path("tasks/two.md")).expect("the file is gone");
    let report = run(&tree.cases, "tasks");
    let missing = row(&report, "tasks/two.md");
    assert_eq!(missing.result, FileResult::Missing);
    assert_eq!(missing.id, Some(two.0));
    assert!(stored(&tree.cases, two).deleted_at.is_none());
    assert_eq!(count(&tree.cases, "items"), items_before);
    assert_eq!(report.counts.failed, 0);
    assert!(!report.has_failures(), "`missing` is not a failure");
    let transactions = count(&tree.cases, "transactions");
    let history = count(&tree.cases, "history");
    assert_eq!(run(&tree.cases, "tasks").counts.unchanged, 3);

    // `archive-missing: true`: the item has `deleted_at`, the result is `archived`, and the
    // history has `item_delete`.
    let cases = tree.reopen(|config| {
        config.sources[1]
            .markdown
            .as_mut()
            .expect("the rules")
            .archive_missing = true;
    });
    let report = run(&cases, "tasks");
    assert_eq!(row(&report, "tasks/two.md").result, FileResult::Archived);
    assert_eq!(stored(&cases, two).deleted_at.as_deref(), Some(T0));
    assert!(operations(&cases, two).contains(&"item_delete".to_string()));
    assert_eq!(count(&cases, "transactions"), transactions + 1);
    assert_eq!(count(&cases, "history"), history + 1);
    assert_eq!(
        count(&cases, "items"),
        items_before,
        "the item stays in the store"
    );

    // The file comes back: the item is undeleted, and the result is `updated`.
    tree.write("tasks/two.md", "# Two\n\nThe second task is short.\n");
    let report = run(&cases, "tasks");
    assert_eq!(row(&report, "tasks/two.md").result, FileResult::Updated);
    let item = stored(&cases, two);
    assert!(item.deleted_at.is_none(), "the item comes back");
    assert_eq!(item.id, two);
    assert_eq!(
        markdowns(&cases, two),
        ["# Two", "The second task is short."]
    );
    assert!(operations(&cases, two).contains(&"item_undelete".to_string()));
    assert_eq!(count(&cases, "items"), items_before);
    assert_eq!(run(&cases, "tasks").counts.unchanged, 4);
}

#[test]
fn the_excluded_file_is_not_in_the_report() {
    let tree = tree();
    let reports = ["plans", "tasks", "memory"].map(|name| run(&tree.cases, name));
    for report in &reports {
        assert!(
            !paths(report).iter().any(|path| path.starts_with("notes/")),
            "{}: {:?}",
            report.source,
            paths(report)
        );
        assert_eq!(report.counts.failed, 0, "{}", report.source);
    }
    assert_eq!(
        [
            reports[0].files.len(),
            reports[1].files.len(),
            reports[2].files.len()
        ],
        [3, 4, 2]
    );
    assert!(
        tree.cases
            .store
            .read(|conn| items::get_by_slug(conn, "scratch", None))
            .expect("the read")
            .is_none(),
        "the file of `notes/` makes no item"
    );

    // The exclude is the reason: the same sources with no exclude and the glob `**` read
    // the file.
    let cases = tree.reopen(|config| {
        for source in &mut config.sources {
            source.glob = "**".to_string();
            source.exclude.clear();
        }
    });
    let report = run(&cases, "plans");
    assert!(
        paths(&report).iter().any(|path| path == "notes/scratch.md"),
        "the glob `**` reads the file of `notes/` without the exclude: {:?}",
        paths(&report)
    );
}

#[test]
fn a_file_that_is_not_utf8_fails_and_the_other_files_import() {
    let tree = tree();
    std::fs::write(tree.path("tasks/bad.md"), b"# Bad\n\n\xff\xfe not text.\n")
        .expect("the file is written");
    let report = run(&tree.cases, "tasks");
    let bad = row(&report, "tasks/bad.md");
    assert_eq!(bad.result, FileResult::Failed);
    assert_eq!(bad.reason.as_deref(), Some(UNREADABLE_ENCODING));
    assert_eq!(bad.id, None);
    // The other files import.
    assert_eq!(report.counts.failed, 1);
    assert_eq!(report.counts.created, 4);
    assert_eq!(listed(&tree.cases, Kind::Task), 4);
    assert!(report.has_failures());

    // A second run gives the same failure and no change.
    let again = run(&tree.cases, "tasks");
    assert_eq!(row(&again, "tasks/bad.md").result, FileResult::Failed);
    assert_eq!(again.counts.unchanged, 4);
    assert!(again.has_failures());
}

#[test]
fn a_file_with_frontmatter_that_does_not_parse_fails_with_the_reason() {
    let tree = tree();
    std::fs::write(
        tree.path("tasks/broken.md"),
        "---\nname: [unclosed\n---\n# Broken\n\nThe body.\n",
    )
    .expect("the file is written");
    let report = run(&tree.cases, "memory");
    assert_eq!(report.counts.failed, 0, "{:?}", report.files);
    let report = run(&tree.cases, "tasks");
    let broken = row(&report, "tasks/broken.md");
    assert_eq!(broken.result, FileResult::Failed);
    let reason = broken.reason.as_deref().expect("the reason");
    assert!(
        reason.starts_with("line 1:") || reason.contains("line 1"),
        "{reason}"
    );
    assert_eq!(report.counts.failed, 1);
    assert_eq!(report.counts.created, 4);
    assert!(report.has_failures());
    assert_eq!(listed(&tree.cases, Kind::Task), 4);
}

#[test]
fn the_same_file_name_in_two_directories_gives_duplicate_key_with_the_key_filename() {
    let tree = tree();
    let cases = tree.reopen(|config| {
        config.sources[1].markdown.as_mut().expect("the rules").key = ImportKey::Filename;
    });
    std::fs::write(
        tree.path("tasks/sub/two.md"),
        "# Two again\n\nA second file with the name `two`.\n",
    )
    .expect("the file is written");
    let report = run(&cases, "tasks");
    // The files are in the order of the paths: `one.md`, `sub/four.md`, `sub/two.md`,
    // `three.md`, `two.md`.
    assert_eq!(
        row(&report, "tasks/sub/two.md").result,
        FileResult::Created,
        "the first file with the name wins"
    );
    let second = row(&report, "tasks/two.md");
    assert_eq!(second.result, FileResult::Failed);
    assert_eq!(second.reason.as_deref(), Some("duplicate key"));
    assert_eq!(second.id, None);
    assert_eq!(report.counts.failed, 1);
    assert_eq!(report.counts.created, 4);
    assert!(report.has_failures());
    // The key of each item of the source is the file name, not the path.
    let mut keys: Vec<String> = cases
        .store
        .read(|conn| import_keys::all_of(conn, "tasks"))
        .expect("the read")
        .into_iter()
        .map(|row| row.key)
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        ["tasks/four", "tasks/one", "tasks/three", "tasks/two"]
    );
}

#[test]
fn an_imported_item_has_the_count_of_its_page() {
    let tree = tree();
    run(&tree.cases, "memory");
    run(&tree.cases, "plans");

    for kind in [Kind::Memory, Kind::Plan] {
        let rows = tree
            .cases
            .list_items(&Caller::Human, listing(kind))
            .unwrap()
            .items;
        assert!(!rows.is_empty());
        for row in &rows {
            assert!(row.token_count > 0, "the item {} has a page", row.slug);
            let count = tree
                .cases
                .store
                .read(|conn| Ok(blocks::page_token_count(&blocks::list(conn, row.id)?)))
                .unwrap();
            assert_eq!(row.token_count as usize, count, "the item {}", row.slug);
        }
    }
}
