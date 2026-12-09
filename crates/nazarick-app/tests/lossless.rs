//! The lossless test of FR-51: an export with `include_phantom`, then an import of that
//! directory as a `nazarick-full` source into an empty database, gives each item back. The
//! test goes through the use cases (`create_item`, `update_item`, `identity`, `release_gate`,
//! `export`, `import`) and reads each item with [`load_item`]. It writes only in a directory
//! of `tempfile::tempdir`.
//!
//! The chain of the test, for each flavor:
//!
//! ```text
//! store A --export 1--> files 1 --import--> store B --export 2--> files 2
//!   files 2 --import--> store C --export 3--> files 3
//! ```
//!
//! * A and B agree on each compared point, with no exception. The store A has one item
//!   with an empty page (a stub that a relation makes): the export writes its file, with
//!   the frontmatter and an empty body, so the item and the relation to it come back.
//! * B and C agree on each compared point, with no exception.
//! * Files 2 and files 3 are equal, byte for byte. Files 2 and files 1 are equal too.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::{App, MockClock, config, identity_request, open, with_gate};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{
    CreateItemRequest, InsertPoint, Operation, RelationInput, UpdateItemRequest,
};
use nazarick_app::use_cases::UseCases;
use nazarick_app::use_cases::auth::authenticate;
use nazarick_core::config::{
    Config, ExportFilter, ExportProfile, Flavor, SourceConfig, SourceFormat,
};
use nazarick_core::model::{BlockKind, Gap, ItemId, Kind, Origin, RelationType, Status};
use nazarick_store::ids;
use nazarick_store::repo::identities::HUMAN_ID;
use nazarick_store::repo::{blocks, items, relations};
use nazarick_transfer::export::ExportOptions;
use nazarick_transfer::full::{Direction, FullBlock, FullItem, load_item};
use nazarick_transfer::import_full::ImportOptions;

/// The name of the source of the imports.
const SOURCE: &str = "backup";

/// The name of the export profiles: one for each flavor.
const PROFILES: [(&str, Flavor); 2] = [("obsidian", Flavor::Obsidian), ("plain", Flavor::Plain)];

/// The kinds of the 8 items of the store A.
const KINDS: [Kind; 8] = Kind::ALL;

/// The number of the items of the export: the 8 items and the item with an empty page.
const EXPORTED: usize = 9;

/// The label of the gate that stays open.
const OPEN_GATE: &str = "g1";

/// The label of the gate that the human releases.
const RELEASED_GATE: &str = "g2";

/// A time in RFC 3339, between [`common::T0`] and [`common::T1`]: the time of the block
/// with an origin `import`.
const T_IMPORT: &str = "2026-11-26T10:30:00.000Z";

/// The page that the human writes on each item: each kind of block, and the 3 forms of gap.
const PAGE: &str = "# Heading of the page\n\n\
A paragraph with **bold** text.\n\n\
- First list item\n  - Nested list item\n\n\
| Name | Value |\n| --- | --- |\n| Alpha | 1 |\n\n\
```rust\nfn main() {}\n```\n\n\
> First quote paragraph\n>\n> Second quote paragraph\n\n\
$$\nx = y + 1\n$$\n\n\
<div class=\"note\">An HTML block.</div>";

/// The fields of an item of the kind `kind`: one value for each field that the kind has.
fn fields(kind: Kind) -> serde_json::Map<String, serde_json::Value> {
    use serde_json::json;
    let value = match kind {
        Kind::Task => json!({ "priority": "High" }),
        Kind::Plan => json!({ "phase": 2, "approved_at": "2026-11-20" }),
        Kind::Ticket => json!({
            "key": "PRINTER-1000",
            "url": "https://example.invalid/tickets/1000",
            "state": "open"
        }),
        Kind::Branch => {
            json!({ "repo": "nazarick", "name": "feature/lossless", "state": "open" })
        }
        Kind::Pr => json!({
            "number": 7,
            "url": "https://example.invalid/pulls/7",
            "state": "open",
            "merged_at": "2026-11-25"
        }),
        Kind::Memory => json!({
            "when_to_read": "Before a change of the format.",
            "code_paths": ["crates/nazarick-transfer/src"]
        }),
        Kind::Skill => json!({ "description": "A skill of the test.", "trigger": "lossless" }),
        Kind::Doc => json!({ "url": "https://example.invalid/doc", "summary": "A document." }),
    };
    value.as_object().expect("an object").clone()
}

/// A request of `create_item` for an item of the kind `kind`: the page [`PAGE`], a tag, the
/// fields of the kind, and the relations `relations`. The project is `nazarick` for one
/// item of each 2; the others have no project.
fn request(kind: Kind, status: Option<&str>, relations: Vec<RelationInput>) -> CreateItemRequest {
    let position = KINDS.iter().position(|other| *other == kind).unwrap_or(0);
    let project = (position % 2 == 1).then(|| "nazarick".to_string());
    CreateItemRequest {
        kind,
        title: format!("Lossless {}", kind.as_str()),
        project,
        status: status.map(|status| Status(status.to_string())),
        slug: Some(format!("lossless-{}", kind.as_str())),
        tags: Some(vec![format!("tag-{}", kind.as_str())]),
        fields: Some(fields(kind)),
        markdown: Some(PAGE.to_string()),
        relations: Some(relations),
        gate: None,
    }
}

fn relation(type_: &str, to: impl Into<String>) -> RelationInput {
    RelationInput {
        type_: RelationType(type_.to_string()),
        to: to.into(),
    }
}

/// The id of the item that the human makes with `request`.
fn create(cases: &UseCases, request: CreateItemRequest) -> ItemId {
    cases
        .create_item(&Caller::HUMAN, request)
        .expect("create_item")
        .id
}

/// The caller of an agent on the branch `branch` with the gate `gate`.
fn agent(app: &App, name: &str, branch: &str, gate: &str) -> Caller {
    let ask = with_gate(identity_request(name, "ws-naz", branch), gate);
    let response = app.use_cases.identity(ask).expect("identity");
    authenticate(&app.use_cases, &response.token).expect("the token")
}

/// The item `id` of the store of `cases`, as a `FullItem`.
fn item(cases: &UseCases, id: ItemId) -> FullItem {
    cases
        .store
        .read(|conn| load_item(conn, id))
        .expect("load_item")
}

/// The items of the store A that the test compares: the 8 items and the item with an
/// empty page (`stub`).
struct Made {
    ids: Vec<ItemId>,
    task: ItemId,
    ticket: ItemId,
    stub: ItemId,
}

/// Makes the store A: one item of each kind, the blocks of the human, of 2 agents on 2
/// branches and of an import, the gates, and the relations, with one stub.
fn make_store_a(root: &Path) -> (App, Made) {
    let app = open(config_with(root, "a", None));
    let cases = &app.use_cases;

    let ticket = create(cases, request(Kind::Ticket, None, Vec::new()));
    let branch = create(cases, request(Kind::Branch, None, Vec::new()));
    // The status of 2 items is not the first status of their kind.
    let plan = create(cases, request(Kind::Plan, Some("Approved"), Vec::new()));
    let task = create(
        cases,
        request(
            Kind::Task,
            Some("Draft"),
            vec![
                relation("has-plan", plan.0.to_string()),
                relation("tracks-ticket", ticket.0.to_string()),
                relation("on-branch", branch.0.to_string()),
                // No item has the key `PRINTER-2256`: the use case makes a stub.
                relation("tracks-ticket", "PRINTER-2256"),
            ],
        ),
    );
    let pr = create(
        cases,
        request(
            Kind::Pr,
            None,
            vec![relation("from-branch", branch.0.to_string())],
        ),
    );
    let doc = create(cases, request(Kind::Doc, None, Vec::new()));
    let memory = create(
        cases,
        request(
            Kind::Memory,
            None,
            vec![relation("see-also", doc.0.to_string())],
        ),
    );
    let skill = create(
        cases,
        request(
            Kind::Skill,
            None,
            vec![relation("documented-in", memory.0.to_string())],
        ),
    );
    // The relations that need an item made after their item.
    add_relations(cases, task, vec![relation("has-pr", pr.0.to_string())]);
    add_relations(
        cases,
        plan,
        vec![relation("has-requirement", doc.0.to_string())],
    );
    add_relations(
        cases,
        ticket,
        vec![relation("see-also", skill.0.to_string())],
    );
    let stub_ids = app
        .use_cases
        .store
        .read(|conn| {
            Ok(
                items::find_by_field(conn, Kind::Ticket, "key", "PRINTER-2256")?
                    .into_iter()
                    .map(|item| item.id)
                    .collect::<Vec<_>>(),
            )
        })
        .expect("find_by_field");
    assert_eq!(stub_ids.len(), 1, "the stub of the key `PRINTER-2256`");
    let stub = stub_ids[0];
    assert_eq!(
        item(cases, stub).blocks.len(),
        0,
        "the page of a stub is empty"
    );
    let ids = vec![task, plan, ticket, branch, pr, memory, skill, doc];

    // Each item has each kind of block and the 3 forms of gap.
    for id in &ids {
        let full = item(cases, *id);
        let kinds: BTreeSet<BlockKind> = full.blocks.iter().map(|block| block.kind).collect();
        let gaps: BTreeSet<Gap> = full.blocks.iter().map(|block| block.gap_before).collect();
        assert_eq!(kinds.len(), 8, "the blocks of #{}: {:?}", id.0, full.blocks);
        assert_eq!(gaps.len(), 3, "the blocks of #{}: {:?}", id.0, full.blocks);
        assert_eq!(full.tags, [format!("tag-{}", full.kind.as_str())]);
        assert!(
            full.blocks
                .iter()
                .all(|block| block.origin == Origin::Human)
        );
    }

    // One block with an origin `import`, at the end of the ticket. The import of the
    // format `nazarick-full` keeps the origin of each block of its file, so a block with
    // that origin comes from a store of the test, through the repository.
    app.use_cases
        .store
        .write(HUMAN_ID, |tx, _| {
            let position = i64::try_from(blocks::list(tx, ticket)?.len()).expect("a position");
            blocks::insert(
                tx,
                blocks::NewBlock {
                    id: ids::next_block_id(tx)?,
                    item_id: ticket,
                    position,
                    kind: BlockKind::Paragraph,
                    gap_before: Gap::Blank,
                    markdown: "A paragraph from an old import.".to_string(),
                    gate_id: None,
                    origin: Origin::Import {
                        source: "old-notes".to_string(),
                    },
                    now: T_IMPORT.to_string(),
                },
            )
            .map(|_| ())
        })
        .expect("the block with an origin import");

    // The 2 agents on 2 branches write a paragraph at the end of each item, at a later
    // time. Each paragraph has the gate of its agent.
    app.clock.set(common::T1);
    for (name, branch_name, gate) in [
        ("agent-a", "f1", OPEN_GATE),
        ("agent-b", "f2", RELEASED_GATE),
    ] {
        let caller = agent(&app, name, branch_name, gate);
        for id in &ids {
            insert_paragraph(
                cases,
                &caller,
                *id,
                format!("A paragraph by {name} on the branch {branch_name}."),
            );
            let full = item(cases, *id);
            let last = full.blocks.last().expect("the new block");
            assert_eq!(last.gate.as_deref(), Some(gate), "the block of the agent");
            assert_eq!(
                last.created_at.as_deref(),
                Some("2026-11-26T11:00:00.000Z"),
                "the time of the block of the agent"
            );
            assert_eq!(
                last.origin,
                Origin::Agent {
                    name: name.to_string(),
                    workspace: "ws-naz".to_string(),
                    branch: branch_name.to_string(),
                }
            );
        }
    }
    // The human releases the gate `g2`. The 8 blocks of `g1` keep an open gate; the 8
    // blocks of `g2` have no gate any more.
    cases
        .release_gate(&Caller::HUMAN, &[RELEASED_GATE.to_string()])
        .expect("release_gate");
    let gates: BTreeSet<Option<String>> = ids
        .iter()
        .flat_map(|id| item(cases, *id).blocks)
        .map(|block| block.gate)
        .collect();
    assert_eq!(gates, BTreeSet::from([None, Some(OPEN_GATE.to_string())]));
    let with_open_gate: Vec<_> = ids
        .iter()
        .map(|id| {
            item(cases, *id)
                .blocks
                .iter()
                .filter(|block| block.gate.is_some())
                .count()
        })
        .collect();
    assert_eq!(
        with_open_gate, [1; 8],
        "one block with an open gate per item"
    );

    (
        app,
        Made {
            ids,
            task,
            ticket,
            stub,
        },
    )
}

/// Adds a paragraph with the Markdown `markdown` at the end of the item `id`.
fn insert_paragraph(cases: &UseCases, caller: &Caller, id: ItemId, markdown: String) {
    let version = item(cases, id).version;
    cases
        .update_item(
            caller,
            UpdateItemRequest {
                id,
                expected_version: version,
                ops: vec![Operation::InsertBlocks {
                    after: InsertPoint::End,
                    markdown,
                }],
            },
        )
        .expect("insert_blocks");
}

/// Adds `relations` to the item `id` with `update_item`.
fn add_relations(cases: &UseCases, id: ItemId, relations: Vec<RelationInput>) {
    let version = item(cases, id).version;
    let ops = relations
        .into_iter()
        .map(|relation| Operation::AddRelation {
            type_: relation.type_,
            to: relation.to,
        })
        .collect();
    cases
        .update_item(
            &Caller::HUMAN,
            UpdateItemRequest {
                id,
                expected_version: version,
                ops,
            },
        )
        .expect("add_relation");
}

/// A config with one export profile for each flavor, in `root/<prefix>-<flavor>`, and with
/// the source [`SOURCE`] on `source` when it is `Some`. The data are in `root/<prefix>/data`.
fn config_with(root: &Path, prefix: &str, source: Option<&Path>) -> Config {
    let exports = PROFILES
        .iter()
        .map(|(name, flavor)| ExportProfile {
            name: name.to_string(),
            flavor: *flavor,
            to: root.join(format!("{prefix}-{name}")),
            where_: ExportFilter::default(),
            layout: Default::default(),
            file_name: "{id}-{slug}.md".to_string(),
        })
        .collect();
    let sources = source
        .map(|path| {
            vec![SourceConfig {
                name: SOURCE.to_string(),
                format: SourceFormat::NazarickFull,
                path: path.to_path_buf(),
                glob: "**/*.md".to_string(),
                exclude: Vec::new(),
                markdown: None,
            }]
        })
        .unwrap_or_default();
    Config {
        exports,
        sources,
        ..config()
    }
    .with_data_dir(root.join(format!("{prefix}/data")))
}

/// Opens an empty store in `root/<name>/nazarick.db`, with the profiles of the flavors in
/// `root/<name>-<flavor>` and the source [`SOURCE`] on `source`.
fn importer(root: &Path, name: &str, source: &Path) -> UseCases {
    let cfg = config_with(root, name, Some(source));
    let clock = Arc::new(MockClock::at(common::T1));
    UseCases::open(
        &root.join(name).join("nazarick.db"),
        "ada",
        None,
        cfg,
        clock,
    )
    .expect("the store of an import")
}

/// Exports the profile `profile` with `include_phantom` and `where` empty. The report has
/// no skipped item: an item with an empty page has its file.
fn export(cases: &UseCases, profile: &str) {
    let report = cases
        .export(
            profile,
            ExportOptions {
                include_phantom: true,
                prune: false,
                dry_run: false,
            },
        )
        .expect("the export");
    assert!(
        report.skipped_items.is_empty(),
        "the skipped items: {:?}",
        report.skipped_items
    );
    assert_eq!(report.written.len(), EXPORTED, "{:?}", report.written);
    assert_eq!(report.items, EXPORTED);
}

/// Imports [`SOURCE`] into `cases`. The report has the 9 items created, no file that
/// failed, and it is in the alphabetical order of the paths. The result gives the warnings
/// of the file of each path.
fn import(cases: &UseCases) -> BTreeMap<PathBuf, Vec<String>> {
    let report = cases
        .import(
            SOURCE,
            ImportOptions {
                dry_run: false,
                replace: false,
            },
        )
        .expect("the import");
    assert_eq!(
        report.counts.created, EXPORTED,
        "the report of the import: {report:?}"
    );
    assert_eq!(
        report.counts.failed, 0,
        "the report of the import: {report:?}"
    );
    let paths: Vec<PathBuf> = report.files.iter().map(|file| file.path.clone()).collect();
    let mut sorted = paths.clone();
    sorted.sort();
    assert_eq!(paths, sorted, "the report is in the order of the paths");
    report
        .files
        .into_iter()
        .map(|file| (file.path, file.warnings))
        .collect()
}

/// The set of the relations of `item`: (type, `true` when the item starts the relation, the
/// id of the other item).
fn relation_set(item: &FullItem) -> BTreeSet<(String, bool, i64)> {
    item.relations
        .iter()
        .map(|relation| {
            (
                relation.type_.clone(),
                relation.direction == Direction::Out,
                relation.to,
            )
        })
        .collect()
}

/// The differences between the item `a` and the item `b`: each system field, the fields,
/// the tags, the relations as a set, and each block. An empty list means that the items
/// agree.
fn differences(a: &FullItem, b: &FullItem) -> Vec<String> {
    let name = format!("the {} #{}", a.kind.as_str(), a.id);
    let mut out = Vec::new();
    macro_rules! same {
        ($($field:ident),+ $(,)?) => {
            $(if a.$field != b.$field {
                out.push(format!(
                    "{name}: `{}` differs: first = {:?}, second = {:?}",
                    stringify!($field),
                    a.$field,
                    b.$field
                ));
            })+
        };
    }
    same!(
        id,
        kind,
        slug,
        title,
        status,
        project,
        tags,
        version,
        source,
        fields,
        created_at,
        updated_at,
        default_origin,
    );

    // The relations, as a set.
    let relations_a = relation_set(a);
    let relations_b = relation_set(b);
    if relations_a != relations_b {
        out.push(format!(
            "{name}: `relations` differ: first = {:?}, second = {:?}",
            relations_a, relations_b
        ));
    }

    // The blocks, by id.
    let blocks_b: BTreeMap<&str, &FullBlock> = b
        .blocks
        .iter()
        .map(|block| (block.id.as_str(), block))
        .collect();
    if a.blocks.len() != b.blocks.len() {
        out.push(format!(
            "{name}: the number of the blocks differs: first = {}, second = {}",
            a.blocks.len(),
            b.blocks.len()
        ));
    }
    for block in &a.blocks {
        let at = format!("{name}, the block `{}`", block.id);
        let Some(other) = blocks_b.get(block.id.as_str()) else {
            out.push(format!(
                "{at} at the position {} of the first store: the second store has no block with that id",
                block.position
            ));
            continue;
        };
        macro_rules! block_same {
            ($($field:ident),+ $(,)?) => {
                $(if block.$field != other.$field {
                    out.push(format!(
                        "{at}: `{}` differs: first = {:?}, second = {:?}",
                        stringify!($field),
                        block.$field,
                        other.$field
                    ));
                })+
            };
        }
        block_same!(
            id, position, kind, gap_before, markdown, gate, origin, created_at, updated_at
        );
    }
    out
}

/// The differences of each item of `ids` in the two stores.
fn differences_of_all(first: &UseCases, second: &UseCases, ids: &[ItemId]) -> Vec<String> {
    ids.iter()
        .flat_map(|id| differences(&item(first, *id), &item(second, *id)))
        .collect()
}

/// The files of `dir` with their bytes: each file with the extension `.md` outside the
/// directory `_nazarick`, by relative path.
fn files_of(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(directory) = stack.pop() {
        for entry in std::fs::read_dir(&directory).expect("read_dir") {
            let entry = entry.expect("an entry");
            let path = entry.path();
            if path.is_dir() {
                if entry.file_name() != "_nazarick" {
                    stack.push(path);
                }
            } else if path.extension().is_some_and(|extension| extension == "md") {
                out.insert(
                    path.strip_prefix(dir)
                        .expect("below the directory")
                        .to_path_buf(),
                    std::fs::read(&path).expect("the bytes of a file"),
                );
            }
        }
    }
    out
}

/// The differences between the files of two directories: a file of one directory only, or
/// a file with other bytes (then the lines that differ).
fn file_differences(first: &Path, second: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let a = files_of(first);
    let b = files_of(second);
    let mut paths: Vec<&PathBuf> = a.keys().chain(b.keys()).collect();
    paths.sort();
    paths.dedup();
    for path in paths {
        match (a.get(path), b.get(path)) {
            (Some(x), Some(y)) if x == y => {}
            (Some(x), Some(y)) => {
                let text_x = String::from_utf8_lossy(x).into_owned();
                let text_y = String::from_utf8_lossy(y).into_owned();
                let lines_x = text_x.lines().collect::<Vec<_>>();
                let lines_y = text_y.lines().collect::<Vec<_>>();
                let mut shown = 0;
                for (index, (line_x, line_y)) in lines_x.iter().zip(&lines_y).enumerate() {
                    if line_x != line_y && shown < 6 {
                        out.push(format!(
                            "{}: line {} differs:\n  first:  {line_x}\n  second: {line_y}",
                            path.display(),
                            index + 1
                        ));
                        shown += 1;
                    }
                }
                if lines_x.len() != lines_y.len() {
                    out.push(format!(
                        "{}: the number of the lines differs: {} and {}",
                        path.display(),
                        lines_x.len(),
                        lines_y.len()
                    ));
                }
            }
            (Some(_), None) => out.push(format!("{}: only in the first", path.display())),
            (None, Some(_)) => out.push(format!("{}: only in the second", path.display())),
            (None, None) => {}
        }
    }
    out
}

#[test]
fn fr51_an_export_then_an_import_into_an_empty_store_is_lossless() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (app, made) = make_store_a(root);
    let a = &app.use_cases;
    let ids = made.ids;
    let stub = made.stub;
    // The items that the test compares: the 8 items with blocks and the item with an
    // empty page.
    let compared: Vec<ItemId> = ids.iter().copied().chain([stub]).collect();

    for (name, _) in PROFILES {
        // 1. The export from the store A, with `include_phantom` and `where` empty. The
        // item with an empty page has its file.
        export(a, name);
        let files_1 = root.join(format!("a-{name}"));

        // 2. The import into the empty store B. Each point agrees, the relation of the
        // task to the item with an empty page included. The report has no warning.
        let b = importer(root, &format!("b-{name}"), &files_1);
        let warnings = import(&b);
        assert!(
            warnings.values().all(Vec::is_empty),
            "the warnings of the import: {warnings:?}"
        );
        let diff = differences_of_all(a, &b, &compared);
        assert!(
            diff.is_empty(),
            "the flavor {name}: the store A and the store that imports its files disagree on {} points:\n{}",
            diff.len(),
            diff.join("\n")
        );
        assert_eq!(item(&b, made.ticket).blocks.len(), 14, "each block is back");
        assert!(
            item(&b, made.ticket).blocks.iter().any(|block| block.origin
                == Origin::Import {
                    source: "old-notes".to_string()
                }),
            "the block with an origin import is back"
        );
        // The item with an empty page came with its id, and it has no block. The relation
        // of the task to it is a relation: no row of the 2 items is dangling.
        assert!(
            b.store
                .read(|conn| items::get(conn, stub))
                .expect("items::get")
                .is_some()
        );
        assert_eq!(item(&b, stub).blocks.len(), 0, "the page is still empty");
        let dangling: Vec<i64> = b
            .store
            .read(|conn| {
                let mut rows = relations::both(conn, made.task)?;
                rows.extend(relations::both(conn, stub)?);
                Ok(rows
                    .iter()
                    .filter(|row| row.dangling)
                    .map(|row| row.to.0)
                    .collect())
            })
            .expect("relations::both");
        assert!(dangling.is_empty(), "the dangling rows: {dangling:?}");

        // 3. A second export from the store B, then an import into the empty store C: the
        // stores agree on each point.
        export(&b, name);
        let files_2 = root.join(format!("b-{name}-{name}"));
        let c = importer(root, &format!("c-{name}"), &files_2);
        let warnings = import(&c);
        assert!(
            warnings.values().all(Vec::is_empty),
            "the warnings of the second import: {warnings:?}"
        );
        let diff = differences_of_all(&b, &c, &compared);
        assert!(
            diff.is_empty(),
            "the flavor {name}: the store B and the store C disagree on {} points:\n{}",
            diff.len(),
            diff.join("\n")
        );

        // 4. A third export from the store C is equal to the second one, byte for byte.
        export(&c, name);
        let files_3 = root.join(format!("c-{name}-{name}"));
        let diff = file_differences(&files_2, &files_3);
        assert!(
            diff.is_empty(),
            "{name}: the export of the store C differs from the export of the store B:\n{}",
            diff.join("\n")
        );
        assert_eq!(files_of(&files_2).len(), EXPORTED);
        assert_eq!(files_of(&files_1).len(), EXPORTED);

        // 5. The export of the store B is equal to the first export, byte for byte, for
        // the 9 files.
        let diff = file_differences(&files_1, &files_2);
        assert!(
            diff.is_empty(),
            "{name}: the export of the store B differs from the export of the store A:\n{}",
            diff.join("\n")
        );
    }
}
