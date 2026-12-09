//! The tests of the export (phase 5a-3). Each test uses a store and a directory of export in a
//! directory of `tempfile::tempdir`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use nazarick_core::config::{ExportFilter, ExportProfile, Flavor as ProfileFlavor};
use nazarick_core::model::{BlockId, BlockKind, Gap, ItemId, Kind, Origin, RelationType, Status};
use nazarick_store::repo::{blocks, gates, items, relations};
use nazarick_store::store::Store;
use nazarick_transfer::export::{ExportOptions, run_export};
use nazarick_transfer::full::{Direction, load_item};
use nazarick_transfer::report::ExportReport;
use sha2::{Digest, Sha256};

const NOW: &str = "2026-11-28T10:00:00.000Z";

/// A store and the directory of the export of a test.
struct Fixture {
    dir: tempfile::TempDir,
    store: Store,
    to: PathBuf,
}

/// Opens a store in a temporary directory. `to` is `export` below it.
fn open() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("nazarick.db"), "ada", None).unwrap();
    let to = dir.path().join("export");
    Fixture { dir, store, to }
}

/// The values of an item of a test. `None` gives the default.
#[derive(Default)]
struct Spec {
    kind: Option<Kind>,
    slug: Option<&'static str>,
    project: Option<&'static str>,
    source: Option<&'static str>,
    status: Option<&'static str>,
}

/// One block of an item: its markdown, and the label of its gate.
type Block<'a> = (&'a str, Option<&'a str>);

/// Makes an item with its blocks, its tags, a project, a source and returns its id. The
/// position of each block is its rank. The first block has the gap `Blank`.
fn make_item(fx: &Fixture, spec: Spec, blocks_of: &[Block<'_>], tags_of: &[&str]) -> ItemId {
    let kind = spec.kind.unwrap_or(Kind::Task);
    let slug = spec.slug.unwrap_or("item");
    fx.store
        .write(1, |tx, _| {
            let item = items::insert(
                tx,
                items::NewItem {
                    kind,
                    slug: slug.to_string(),
                    title: format!("Title {slug}"),
                    project: spec.project.map(str::to_string),
                    status: Status(spec.status.unwrap_or("Initial").to_string()),
                    fields: serde_json::Map::new(),
                    source: spec.source.map(str::to_string),
                    now: NOW.to_string(),
                },
            )?;
            items::set_tags(
                tx,
                item.id,
                &tags_of
                    .iter()
                    .map(|tag| tag.to_string())
                    .collect::<Vec<_>>(),
            )?;
            for (position, (markdown, gate)) in blocks_of.iter().enumerate() {
                let gate_id = match gate {
                    Some(label) => Some(gates::get_by_label(tx, label)?.unwrap().id),
                    None => None,
                };
                blocks::insert(
                    tx,
                    blocks::NewBlock {
                        id: BlockId(format!(
                            "{}{:06}",
                            "abcdefghijkl".as_bytes()[position % 12] as char,
                            item.id.0
                        )),
                        item_id: item.id,
                        position: position as i64,
                        kind: BlockKind::Paragraph,
                        gap_before: if position == 0 {
                            Gap::Blank
                        } else {
                            Gap::Newline
                        },
                        markdown: markdown.to_string(),
                        gate_id,
                        origin: Origin::Human,
                        now: NOW.to_string(),
                    },
                )?;
            }
            Ok(item.id)
        })
        .unwrap()
}

/// Makes a gate with the label `label`.
fn make_gate(fx: &Fixture, label: &str) {
    fx.store
        .write(1, |tx, _| {
            gates::insert(tx, label, nazarick_core::model::GateState::Open, NOW).map(|_| ())
        })
        .unwrap();
}

/// Adds the relation `type_` from `from` to `to`.
fn relate(fx: &Fixture, from: ItemId, type_: &str, to: ItemId) {
    fx.store
        .write(1, |tx, _| {
            relations::add(tx, from, &RelationType(type_.to_string()), to, NOW)
        })
        .unwrap();
}

/// Marks the item as deleted.
fn delete(fx: &Fixture, id: ItemId) {
    fx.store
        .write(1, |tx, _| {
            items::set_deleted_at(tx, id, Some(NOW.to_string()))
        })
        .unwrap();
}

/// A profile with the default layout and file name, and an empty filter.
fn profile(to: &Path) -> ExportProfile {
    ExportProfile {
        name: "main".to_string(),
        flavor: ProfileFlavor::Obsidian,
        to: to.to_path_buf(),
        where_: ExportFilter::default(),
        layout: BTreeMap::new(),
        file_name: "{id}-{slug}.md".to_string(),
    }
}

/// Runs the export with `options` on the connection of the store.
fn export(
    fx: &Fixture,
    profile: &ExportProfile,
    options: &ExportOptions,
) -> Result<ExportReport, nazarick_core::error::Error> {
    fx.store
        .read(|conn| run_export(conn, profile, options, NOW))
}

/// The paths of `entries`, as strings.
fn paths_of(entries: &[nazarick_transfer::report::FileEntry]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| entry.path.to_string_lossy().into_owned())
        .collect()
}

/// The JSON of the manifest.
fn manifest(fx: &Fixture) -> serde_json::Value {
    let text = fs::read_to_string(fx.to.join("_nazarick/manifest.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// The SHA-256 of a file, in lowercase hex.
fn hash_of(path: &Path) -> String {
    Sha256::digest(fs::read(path).unwrap())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The ids of the skipped items.
fn skipped_ids(report: &ExportReport) -> Vec<i64> {
    report.skipped_items.iter().map(|item| item.id).collect()
}

// ---------------------------------------------------------------------------------------------
// load_item

#[test]
fn load_item_gives_the_blocks_in_order_with_the_labels_of_the_gates() {
    let fx = open();
    make_gate(&fx, "login");
    let a = make_item(
        &fx,
        Spec::default(),
        &[("First.", None), ("Second.", Some("login"))],
        &["rust"],
    );
    let b = make_item(
        &fx,
        Spec {
            slug: Some("other"),
            ..Spec::default()
        },
        &[("Other.", None)],
        &[],
    );

    let full = fx.store.read(|conn| load_item(conn, a)).unwrap();

    assert_eq!(full.id, a.0);
    assert_eq!(full.format, "nazarick-full");
    assert_eq!(full.tags, vec!["rust"]);
    assert_eq!(full.default_origin, Origin::Human);
    assert_eq!(full.created_at, NOW);
    let blocks: Vec<(&str, i64, &str, Gap, Option<&str>)> = full
        .blocks
        .iter()
        .map(|block| {
            (
                block.id.as_str(),
                block.position,
                block.markdown.as_str(),
                block.gap_before,
                block.gate.as_deref(),
            )
        })
        .collect();
    assert_eq!(blocks[0], ("a000001", 0, "First.", Gap::Blank, None));
    assert_eq!(
        blocks[1],
        ("b000001", 1, "Second.", Gap::Newline, Some("login"))
    );
    assert_eq!(blocks.len(), 2);
    let _ = b;
}

#[test]
fn load_item_lists_the_relations_in_both_directions() {
    let fx = open();
    let a = make_item(&fx, Spec::default(), &[("A.", None)], &[]);
    let b = make_item(
        &fx,
        Spec {
            slug: Some("other"),
            ..Spec::default()
        },
        &[("B.", None)],
        &[],
    );
    relate(&fx, a, "refs", b);
    relate(&fx, b, "parent", a);

    let full = fx.store.read(|conn| load_item(conn, a)).unwrap();

    assert_eq!(full.relations.len(), 2);
    let out = full
        .relations
        .iter()
        .find(|relation| relation.type_ == "refs")
        .unwrap();
    assert_eq!(out.direction, Direction::Out);
    assert_eq!(out.to, b.0);
    assert_eq!(out.other.slug, "other");
    assert_eq!(out.other.title, "Title other");
    assert!(!out.other.deleted);
    let inc = full
        .relations
        .iter()
        .find(|relation| relation.type_ == "parent")
        .unwrap();
    assert_eq!(inc.direction, Direction::In);
    assert_eq!(inc.to, b.0);
}

// ---------------------------------------------------------------------------------------------
// Selection

/// Makes four items: a task of the project `p1` with the source `docs`, a plan of the project
/// `p2` with no source, a task with the status `Done`, and a memory.
fn four_items(fx: &Fixture) -> [ItemId; 4] {
    [
        make_item(
            fx,
            Spec {
                kind: Some(Kind::Task),
                slug: Some("one"),
                project: Some("p1"),
                source: Some("docs"),
                ..Spec::default()
            },
            &[("One.", None)],
            &[],
        ),
        make_item(
            fx,
            Spec {
                kind: Some(Kind::Plan),
                slug: Some("two"),
                project: Some("p2"),
                ..Spec::default()
            },
            &[("Two.", None)],
            &[],
        ),
        make_item(
            fx,
            Spec {
                kind: Some(Kind::Task),
                slug: Some("three"),
                status: Some("Done"),
                ..Spec::default()
            },
            &[("Three.", None)],
            &[],
        ),
        make_item(
            fx,
            Spec {
                kind: Some(Kind::Memory),
                slug: Some("four"),
                ..Spec::default()
            },
            &[("Four.", None)],
            &[],
        ),
    ]
}

/// The ids of the items of the files of the report.
fn file_ids(report: &ExportReport) -> Vec<i64> {
    let mut ids: Vec<i64> = report
        .written
        .iter()
        .chain(&report.unchanged)
        .map(|entry| entry.id)
        .collect();
    ids.sort_unstable();
    ids
}

#[test]
fn each_filter_of_where_selects_its_items() {
    let fx = open();
    let [one, two, three, four] = four_items(&fx);

    let ids = |filter: ExportFilter| {
        let mut profile = profile(&fx.to);
        profile.where_ = filter;
        file_ids(&export(&fx, &profile, &ExportOptions::default()).unwrap())
    };

    assert_eq!(
        ids(ExportFilter::default()),
        vec![one.0, two.0, three.0, four.0]
    );
    assert_eq!(
        ids(ExportFilter {
            kinds: vec![Kind::Plan, Kind::Memory],
            ..Default::default()
        }),
        vec![two.0, four.0]
    );
    assert_eq!(
        ids(ExportFilter {
            projects: vec!["p1".to_string()],
            ..Default::default()
        }),
        vec![one.0]
    );
    assert_eq!(
        ids(ExportFilter {
            sources: vec!["docs".to_string()],
            ..Default::default()
        }),
        vec![one.0]
    );
    assert_eq!(
        ids(ExportFilter {
            statuses: vec![Status("Done".to_string())],
            ..Default::default()
        }),
        vec![three.0]
    );
    assert_eq!(
        ids(ExportFilter {
            kinds: vec![Kind::Task],
            statuses: vec![Status("Done".to_string())],
            ..Default::default()
        }),
        vec![three.0]
    );
}

#[test]
fn a_deleted_item_is_out() {
    let fx = open();
    let a = make_item(&fx, Spec::default(), &[("A.", None)], &[]);
    let b = make_item(
        &fx,
        Spec {
            slug: Some("gone"),
            ..Spec::default()
        },
        &[("B.", None)],
        &[],
    );
    delete(&fx, b);

    let report = export(&fx, &profile(&fx.to), &ExportOptions::default()).unwrap();

    assert_eq!(file_ids(&report), vec![a.0]);
}

#[test]
fn an_item_with_gated_blocks_only_is_skipped_or_written() {
    let fx = open();
    make_gate(&fx, "login");
    let a = make_item(
        &fx,
        Spec::default(),
        &[("A.", Some("login")), ("A2.", Some("login"))],
        &[],
    );

    let report = export(&fx, &profile(&fx.to), &ExportOptions::default()).unwrap();
    assert!(report.written.is_empty());
    assert_eq!(skipped_ids(&report), vec![a.0]);
    assert_eq!(report.skipped_items[0].reason, "no_common_block");
    // No file, but the manifest of the run.
    assert!(!fx.to.join("task").exists());
    assert_eq!(manifest(&fx)["files"], serde_json::json!([]));

    let report = export(
        &fx,
        &profile(&fx.to),
        &ExportOptions {
            include_phantom: true,
            ..ExportOptions::default()
        },
    )
    .unwrap();
    assert_eq!(skipped_ids(&report), Vec::<i64>::new());
    assert_eq!(file_ids(&report), vec![a.0]);
    assert_eq!(report.blocks, 2);
    let text = fs::read_to_string(fx.to.join(format!("task/{}-item.md", a.0))).unwrap();
    assert!(text.contains("\"gate\": \"login\""), "{text}");
}

#[test]
fn an_item_with_a_gated_block_and_a_common_block_loses_the_gated_block() {
    let fx = open();
    make_gate(&fx, "login");
    let a = make_item(
        &fx,
        Spec::default(),
        &[("Gated.", Some("login")), ("Common.", None)],
        &[],
    );

    let report = export(&fx, &profile(&fx.to), &ExportOptions::default()).unwrap();

    assert_eq!(file_ids(&report), vec![a.0]);
    assert_eq!(report.blocks, 1);
    let full = fx.store.read(|conn| load_item(conn, a)).unwrap();
    assert!(full.blocks[0].gate.as_deref() == Some("login"));
    let text = fs::read_to_string(fx.to.join(format!("task/{}-item.md", a.0))).unwrap();
    assert!(text.contains("Common."), "{text}");
    assert!(!text.contains("Gated."), "{text}");
}

#[test]
fn an_item_with_no_block_is_written_with_an_empty_body() {
    let fx = open();
    let a = make_item(&fx, Spec::default(), &[], &[]);
    let b = make_item(
        &fx,
        Spec {
            slug: Some("full"),
            ..Spec::default()
        },
        &[("B.", None)],
        &[],
    );
    relate(&fx, b, "see-also", a);

    for include_phantom in [false, true] {
        let report = export(
            &fx,
            &profile(&fx.to),
            &ExportOptions {
                include_phantom,
                ..ExportOptions::default()
            },
        )
        .unwrap();

        assert_eq!(skipped_ids(&report), Vec::<i64>::new());
        assert_eq!(file_ids(&report), vec![a.0, b.0]);
        assert_eq!(report.items, 2);
        assert_eq!(report.blocks, 1);
    }
    // The file of the item with no block: the frontmatter, then an empty body.
    let text = fs::read_to_string(fx.to.join(format!("task/{}-item.md", a.0))).unwrap();
    let (frontmatter, body) = text
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .expect("the end of the frontmatter");
    assert!(frontmatter.starts_with("format: nazarick-full"), "{text}");
    let body = body
        .split_once("<!-- nz-relations -->")
        .map_or(body, |(before, _)| before);
    assert!(body.trim().is_empty(), "{text}");
    let file_of_b = fs::read_to_string(fx.to.join(format!("task/{}-full.md", b.0))).unwrap();
    assert!(
        file_of_b.contains("- see-also \u{2192} [["),
        "a link to the item with no block: {file_of_b}"
    );
}

// ---------------------------------------------------------------------------------------------
// Files

#[test]
fn the_directories_are_made_and_a_second_run_keeps_each_file() {
    let fx = open();
    let a = make_item(&fx, Spec::default(), &[("A.", None)], &[]);
    let b = make_item(
        &fx,
        Spec {
            kind: Some(Kind::Memory),
            slug: Some("note"),
            ..Spec::default()
        },
        &[("B.", None)],
        &[],
    );

    let first = export(&fx, &profile(&fx.to), &ExportOptions::default()).unwrap();

    assert_eq!(
        paths_of(&first.written),
        vec![format!("task/{a}-item.md"), format!("memory/{b}-note.md")]
    );
    assert!(first.unchanged.is_empty());
    assert_eq!((first.items, first.blocks), (2, 2));
    assert_eq!(first.flavor, "obsidian");
    assert!(fx.to.join(format!("task/{a}-item.md")).is_file());
    assert!(fx.to.join(format!("memory/{b}-note.md")).is_file());

    let second = export(&fx, &profile(&fx.to), &ExportOptions::default()).unwrap();

    assert!(second.written.is_empty());
    assert_eq!(paths_of(&second.unchanged), paths_of(&first.written));
}

#[test]
fn a_change_in_the_store_gives_a_written_file() {
    let fx = open();
    let a = make_item(&fx, Spec::default(), &[("A.", None)], &[]);
    export(&fx, &profile(&fx.to), &ExportOptions::default()).unwrap();
    fx.store
        .write(1, |tx, _| items::set_tags(tx, a, &["new".to_string()]))
        .unwrap();

    let report = export(&fx, &profile(&fx.to), &ExportOptions::default()).unwrap();

    assert_eq!(paths_of(&report.written), vec![format!("task/{a}-item.md")]);
}

#[test]
fn a_dry_run_writes_nothing() {
    let fx = open();
    let a = make_item(&fx, Spec::default(), &[("A.", None)], &[]);
    let profile = profile(&fx.to);

    let report = export(
        &fx,
        &profile,
        &ExportOptions {
            dry_run: true,
            prune: true,
            ..ExportOptions::default()
        },
    )
    .unwrap();

    assert!(report.dry_run);
    assert_eq!(paths_of(&report.written), vec![format!("task/{a}-item.md")]);
    assert_eq!(report.items, 1);
    assert!(!fx.to.exists(), "the directory of the export is made");
    let _ = &profile;
}

#[test]
fn the_manifest_has_each_file_with_the_hash_of_its_content() {
    let fx = open();
    let a = make_item(&fx, Spec::default(), &[("A.", None)], &[]);
    let b = make_item(
        &fx,
        Spec {
            slug: Some("second"),
            ..Spec::default()
        },
        &[("B.", None)],
        &[],
    );
    export(&fx, &profile(&fx.to), &ExportOptions::default()).unwrap();
    // The second run writes `b` only, and keeps `a`: the manifest has the two.
    let _ = b;

    let manifest = manifest(&fx);

    assert_eq!(manifest["format"], "nazarick-manifest");
    assert_eq!(manifest["version"], 1);
    assert_eq!(manifest["profile"], "main");
    assert_eq!(manifest["at"], NOW);
    let files = manifest["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    for (file, path) in files
        .iter()
        .zip([format!("task/{a}-item.md"), format!("task/{b}-second.md")])
    {
        assert_eq!(file["path"], path);
        assert_eq!(file["sha256"], hash_of(&fx.to.join(&path)));
    }
}

#[test]
fn the_prune_deletes_the_files_that_left_the_selection_and_nothing_else() {
    let fx = open();
    let a = make_item(&fx, Spec::default(), &[("A.", None)], &[]);
    let b = make_item(
        &fx,
        Spec {
            slug: Some("gone"),
            ..Spec::default()
        },
        &[("B.", None)],
        &[],
    );
    export(&fx, &profile(&fx.to), &ExportOptions::default()).unwrap();
    fs::write(fx.to.join("notes.txt"), "other").unwrap();
    fs::create_dir_all(fx.to.join("task/extra")).unwrap();
    fs::write(fx.to.join("task/extra/other.md"), "other").unwrap();
    let mut profile = profile(&fx.to);
    profile.where_.kinds = vec![Kind::Memory];

    let report = export(
        &fx,
        &profile,
        &ExportOptions {
            prune: true,
            ..ExportOptions::default()
        },
    )
    .unwrap();

    assert_eq!(
        report.pruned,
        vec![
            PathBuf::from(format!("task/{a}-item.md")),
            PathBuf::from(format!("task/{b}-gone.md"))
        ]
    );
    assert!(!fx.to.join(format!("task/{a}-item.md")).exists());
    assert!(!fx.to.join(format!("task/{b}-gone.md")).exists());
    assert_eq!(
        fs::read_to_string(fx.to.join("notes.txt")).unwrap(),
        "other"
    );
    assert_eq!(
        fs::read_to_string(fx.to.join("task/extra/other.md")).unwrap(),
        "other"
    );
    assert_eq!(manifest(&fx)["files"].as_array().unwrap().len(), 0);
}

#[test]
fn the_prune_keeps_the_files_that_the_run_did_not_write_but_kept() {
    let fx = open();
    let a = make_item(&fx, Spec::default(), &[("A.", None)], &[]);
    let b = make_item(
        &fx,
        Spec {
            slug: Some("gone"),
            ..Spec::default()
        },
        &[("B.", None)],
        &[],
    );
    export(&fx, &profile(&fx.to), &ExportOptions::default()).unwrap();
    delete(&fx, b);

    let report = export(
        &fx,
        &profile(&fx.to),
        &ExportOptions {
            prune: true,
            ..ExportOptions::default()
        },
    )
    .unwrap();

    assert!(report.written.is_empty());
    assert_eq!(
        paths_of(&report.unchanged),
        vec![format!("task/{a}-item.md")]
    );
    assert_eq!(
        report.pruned,
        vec![PathBuf::from(format!("task/{b}-gone.md"))]
    );
    assert!(fx.to.join(format!("task/{a}-item.md")).is_file());
}

#[test]
fn without_the_prune_the_files_of_the_last_run_stay() {
    let fx = open();
    let a = make_item(&fx, Spec::default(), &[("A.", None)], &[]);
    let b = make_item(
        &fx,
        Spec {
            slug: Some("gone"),
            ..Spec::default()
        },
        &[("B.", None)],
        &[],
    );
    export(&fx, &profile(&fx.to), &ExportOptions::default()).unwrap();
    delete(&fx, b);

    let report = export(&fx, &profile(&fx.to), &ExportOptions::default()).unwrap();

    assert!(report.pruned.is_empty());
    assert!(fx.to.join(format!("task/{b}-gone.md")).is_file());
    let _ = a;
}

#[test]
fn the_prune_with_no_previous_manifest_deletes_nothing() {
    let fx = open();
    let a = make_item(&fx, Spec::default(), &[("A.", None)], &[]);
    fs::create_dir_all(fx.to.join("task")).unwrap();
    fs::write(fx.to.join("task/other.md"), "other").unwrap();

    let report = export(
        &fx,
        &profile(&fx.to),
        &ExportOptions {
            prune: true,
            ..ExportOptions::default()
        },
    )
    .unwrap();

    assert!(report.pruned.is_empty());
    assert_eq!(
        fs::read_to_string(fx.to.join("task/other.md")).unwrap(),
        "other"
    );
    assert!(fx.to.join(format!("task/{a}-item.md")).is_file());
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_on_the_path_of_a_file_gives_an_error_and_writes_nothing() {
    let fx = open();
    let a = make_item(&fx, Spec::default(), &[("A.", None)], &[]);
    let b = make_item(
        &fx,
        Spec {
            kind: Some(Kind::Memory),
            slug: Some("note"),
            ..Spec::default()
        },
        &[("B.", None)],
        &[],
    );
    fs::create_dir_all(&fx.to).unwrap();
    fs::create_dir_all(fx.dir.path().join("elsewhere")).unwrap();
    std::os::unix::fs::symlink(fx.dir.path().join("elsewhere"), fx.to.join("memory")).unwrap();

    let error = export(&fx, &profile(&fx.to), &ExportOptions::default()).unwrap_err();

    assert!(
        error
            .message
            .contains(&fx.to.join("memory").to_string_lossy().to_string()),
        "{}",
        error.message
    );
    assert!(!fx.to.join(format!("task/{a}-item.md")).exists());
    assert!(!fx.to.join(format!("elsewhere/{b}-note.md")).exists());
    assert!(!fx.to.join("_nazarick").exists());
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_for_a_file_gives_an_error_and_writes_nothing() {
    let fx = open();
    let a = make_item(&fx, Spec::default(), &[("A.", None)], &[]);
    let target = fx.dir.path().join("target.md");
    fs::write(&target, "target").unwrap();
    fs::create_dir_all(fx.to.join("task")).unwrap();
    let path = format!("task/{a}-item.md");
    std::os::unix::fs::symlink(&target, fx.to.join(&path)).unwrap();

    let error = export(&fx, &profile(&fx.to), &ExportOptions::default()).unwrap_err();

    assert!(error.message.contains(&path), "{}", error.message);
    assert_eq!(fs::read_to_string(&target).unwrap(), "target");
    assert!(!fx.to.join("_nazarick").exists());
}

// ---------------------------------------------------------------------------------------------
// More

#[test]
fn the_placeholders_of_the_file_name_and_the_layout_give_the_path() {
    let fx = open();
    let a = make_item(&fx, Spec::default(), &[("A.", None)], &[]);
    let mut profile = profile(&fx.to);
    profile.file_name = "{kind}-{slug}.md".to_string();
    profile.layout.insert(Kind::Task, "work/tasks".to_string());

    let report = export(&fx, &profile, &ExportOptions::default()).unwrap();

    assert_eq!(paths_of(&report.written), vec!["work/tasks/task-item.md"]);
    assert!(fx.to.join("work/tasks/task-item.md").is_file());
    let _ = a;
}

#[test]
fn a_path_that_goes_above_to_gives_an_error() {
    let fx = open();
    make_item(&fx, Spec::default(), &[("A.", None)], &[]);

    let mut above_by_name = profile(&fx.to);
    above_by_name.file_name = "../{slug}.md".to_string();
    let error = export(&fx, &above_by_name, &ExportOptions::default()).unwrap_err();
    assert!(error.message.contains("../item.md"), "{}", error.message);

    let mut above_by_layout = profile(&fx.to);
    above_by_layout.layout.insert(Kind::Task, "..".to_string());
    let error = export(&fx, &above_by_layout, &ExportOptions::default()).unwrap_err();
    assert!(error.message.contains(".."), "{}", error.message);

    assert!(!fx.to.exists());
}

#[test]
fn a_link_between_two_items_of_the_export_is_relative() {
    let fx = open();
    let a = make_item(&fx, Spec::default(), &[("A.", None)], &[]);
    let b = make_item(
        &fx,
        Spec {
            kind: Some(Kind::Memory),
            slug: Some("note"),
            ..Spec::default()
        },
        &[("B.", None)],
        &[],
    );
    relate(&fx, a, "refs", b);

    let report = export(&fx, &profile(&fx.to), &ExportOptions::default()).unwrap();
    assert_eq!(report.items, 2);
    // Obsidian resolves a wikilink by the name of the file.
    let text = fs::read_to_string(fx.to.join(format!("task/{a}-item.md"))).unwrap();
    assert!(text.contains(&format!("[[{b}-note|Title note]]")), "{text}");
    let back = fs::read_to_string(fx.to.join(format!("memory/{b}-note.md"))).unwrap();
    assert!(back.contains(&format!("[[{a}-item|Title item]]")), "{back}");

    // The flavor `plain` gives a Markdown link with the path relative to the file.
    let mut plain = profile(&fx.dir.path().join("plain"));
    plain.flavor = ProfileFlavor::Plain;
    let report = export(&fx, &plain, &ExportOptions::default()).unwrap();
    assert_eq!(report.flavor, "plain");
    let text = fs::read_to_string(plain.to.join(format!("task/{a}-item.md"))).unwrap();
    assert!(
        text.contains(&format!("[Title note](../memory/{b}-note.md)")),
        "{text}"
    );
    let target = plain.to.join("task").join(format!("../memory/{b}-note.md"));
    assert!(target.is_file());
    let back = fs::read_to_string(plain.to.join(format!("memory/{b}-note.md"))).unwrap();
    assert!(
        back.contains(&format!("[Title item](../task/{a}-item.md)")),
        "{back}"
    );
}

#[test]
fn a_link_in_the_same_directory_has_no_parent() {
    let fx = open();
    let a = make_item(&fx, Spec::default(), &[("A.", None)], &[]);
    let b = make_item(
        &fx,
        Spec {
            slug: Some("second"),
            ..Spec::default()
        },
        &[("B.", None)],
        &[],
    );
    relate(&fx, a, "refs", b);

    export(&fx, &profile(&fx.to), &ExportOptions::default()).unwrap();

    let text = fs::read_to_string(fx.to.join(format!("task/{a}-item.md"))).unwrap();
    assert!(
        text.contains(&format!("[[{b}-second|Title second]]")),
        "{text}"
    );
}

#[test]
fn a_relation_to_an_item_outside_the_export_is_a_text_line() {
    let fx = open();
    let a = make_item(&fx, Spec::default(), &[("A.", None)], &[]);
    let b = make_item(
        &fx,
        Spec {
            kind: Some(Kind::Memory),
            slug: Some("note"),
            ..Spec::default()
        },
        &[("B.", None)],
        &[],
    );
    let c = make_item(
        &fx,
        Spec {
            slug: Some("dead"),
            ..Spec::default()
        },
        &[("C.", None)],
        &[],
    );
    delete(&fx, c);
    relate(&fx, a, "refs", b);
    relate(&fx, a, "refs", c);
    let mut profile = profile(&fx.to);
    profile.where_.kinds = vec![Kind::Task];

    export(&fx, &profile, &ExportOptions::default()).unwrap();

    let text = fs::read_to_string(fx.to.join(format!("task/{a}-item.md"))).unwrap();
    assert!(
        text.contains(&format!("- refs \u{2192} #{b} memory: Title note")),
        "{text}"
    );
    assert!(
        text.contains(&format!("- refs \u{2192} #{c} task: Title dead (deleted)")),
        "{text}"
    );
    assert!(!text.contains("[["), "{text}");
}

#[test]
fn the_report_is_json_with_no_unknown_field() {
    let fx = open();
    let a = make_item(&fx, Spec::default(), &[("A.", None)], &[]);
    let report = export(&fx, &profile(&fx.to), &ExportOptions::default()).unwrap();

    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["profile"], "main");
    assert_eq!(json["written"][0]["id"], a.0);
    assert!(serde_json::from_value::<ExportReport>(json).is_ok());
    let mut other = serde_json::to_value(&report).unwrap();
    other["extra"] = serde_json::json!(1);
    assert!(serde_json::from_value::<ExportReport>(other).is_err());
}
