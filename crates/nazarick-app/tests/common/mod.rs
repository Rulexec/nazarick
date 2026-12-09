//! The helpers of the integration tests of `nazarick-app`.
//!
//! Each test opens a database file in a directory of `tempfile::tempdir`, with a mock clock.
//! The directory lives as long as the [`App`].

#![allow(dead_code)]

mod fixture_corpus;
#[allow(unused_imports)]
pub use fixture_corpus::*;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::{Mutex, MutexGuard, PoisonError};

use jiff::Timestamp;
use nazarick_app::clock::Clock;
use nazarick_app::dto::IdentityRequest;
use nazarick_app::use_cases::UseCases;
use nazarick_core::config::{Config, ProjectConfig};
use nazarick_core::model::{Block, BlockId, BlockKind, Gap, Item, ItemId, Kind, Origin, Status};
use nazarick_store::ids;
use nazarick_store::repo::gates;
use nazarick_store::repo::history::HistoryRow;
use nazarick_store::repo::identities::HUMAN_ID;
use nazarick_store::repo::{blocks, history, items};
use serde_json::Map;

/// The time of the start of each test.
pub const T0: &str = "2026-11-26T10:00:00.000Z";

/// A time after [`T0`].
pub const T1: &str = "2026-11-26T11:00:00.000Z";

/// A clock with a time that the test sets.
pub struct MockClock(Mutex<Timestamp>);

impl MockClock {
    /// A clock at the time `time`.
    pub fn at(time: &str) -> MockClock {
        MockClock(Mutex::new(time.parse().expect("the time is RFC 3339 text")))
    }

    /// Puts the clock at the time `time`.
    pub fn set(&self, time: &str) {
        *self.lock() = time.parse().expect("the time is RFC 3339 text");
    }

    fn lock(&self) -> MutexGuard<'_, Timestamp> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Clock for MockClock {
    fn now(&self) -> Timestamp {
        *self.lock()
    }
}

/// A database file in its own directory, with the use cases and the clock of the tests.
pub struct App {
    pub dir: tempfile::TempDir,
    pub clock: Arc<MockClock>,
    pub use_cases: UseCases,
}

/// Opens a database file in a new temporary directory with the config `config`. The clock is
/// at [`T0`], and the human identity has the name `ada`.
pub fn open(config: Config) -> App {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(MockClock::at(T0));
    let use_cases = UseCases::open(
        &dir.path().join("nazarick.db"),
        "ada",
        None,
        config,
        clock.clone(),
    )
    .unwrap();
    App {
        dir,
        clock,
        use_cases,
    }
}

/// The config of the tests: the project `nazarick` has the trunk `stable` and the workspace
/// `ws-naz`. `stable` is not a default trunk, and `main` is not the trunk of `nazarick`.
pub fn config() -> Config {
    let mut projects = BTreeMap::new();
    projects.insert(
        "nazarick".to_string(),
        ProjectConfig {
            trunk: "stable".to_string(),
            workspaces: vec!["ws-naz".to_string()],
            ..ProjectConfig::default()
        },
    );
    Config {
        projects,
        ..Config::default()
    }
}

/// The config of the tests with a second project: `sample_app` (the trunk `main`, no
/// workspace). With `nazarick`, the tests have two projects.
pub fn two_projects() -> Config {
    let mut projects = config().projects;
    projects.insert(
        "sample_app".to_string(),
        ProjectConfig {
            trunk: "main".to_string(),
            workspaces: Vec::new(),
            ..ProjectConfig::default()
        },
    );
    Config {
        projects,
        ..Config::default()
    }
}

/// A request of `identity` without `project` and without `gate`.
pub fn identity_request(name: &str, workspace: &str, branch: &str) -> IdentityRequest {
    IdentityRequest {
        name: name.to_string(),
        workspace: workspace.to_string(),
        branch: branch.to_string(),
        project: None,
        gate: None,
    }
}

/// The request with the project `project`.
pub fn with_project(mut request: IdentityRequest, project: &str) -> IdentityRequest {
    request.project = Some(project.to_string());
    request
}

/// The request with the gate `gate`.
pub fn with_gate(mut request: IdentityRequest, gate: &str) -> IdentityRequest {
    request.gate = Some(gate.to_string());
    request
}

/// The labels of a list, as the use cases take them.
pub fn labels(labels: &[&str]) -> Vec<String> {
    labels.iter().map(|label| label.to_string()).collect()
}

/// Inserts an item of the kind `memory` through the repository of the store.
pub fn insert_item(app: &App, slug: &str) -> Item {
    app.use_cases
        .store
        .write(HUMAN_ID, |tx, _| {
            items::insert(
                tx,
                items::NewItem {
                    kind: Kind::Memory,
                    slug: slug.to_string(),
                    title: slug.to_uppercase(),
                    project: None,
                    status: Status("Active".to_string()),
                    fields: Map::new(),
                    source: None,
                    now: T0.to_string(),
                },
            )
        })
        .unwrap()
}

/// Inserts a block of the item `item_id` at the position `position`, with the gate that has
/// the label `gate` when `gate` is `Some`. A human wrote it. Its times are the time of the
/// clock.
pub fn insert_block(
    app: &App,
    item_id: ItemId,
    position: i64,
    markdown: &str,
    gate: Option<&str>,
) -> Block {
    let now = app.use_cases.now();
    app.use_cases
        .store
        .write(HUMAN_ID, |tx, _| {
            let gate_id = match gate {
                Some(label) => Some(
                    gates::get_by_label(tx, label)?
                        .ok_or_else(|| nazarick_core::error::Error::internal("no gate"))?
                        .id,
                ),
                None => None,
            };
            blocks::insert(
                tx,
                blocks::NewBlock {
                    id: ids::next_block_id(tx)?,
                    item_id,
                    position,
                    kind: BlockKind::Paragraph,
                    gap_before: Gap::Newline,
                    markdown: markdown.to_string(),
                    gate_id,
                    origin: Origin::Human,
                    now,
                },
            )
        })
        .unwrap()
}

/// The history of the database, the newest entry first.
pub fn history(app: &App) -> Vec<HistoryRow> {
    app.use_cases
        .store
        .read(|conn| history::latest(conn, 1000))
        .unwrap()
}

/// The blocks of the page of the item `item_id`.
pub fn blocks_of(app: &App, item_id: ItemId) -> Vec<Block> {
    app.use_cases
        .store
        .read(|conn| blocks::list(conn, item_id))
        .unwrap()
}

/// The ids of the blocks, in the order of the blocks.
pub fn block_ids(blocks: &[Block]) -> Vec<BlockId> {
    blocks.iter().map(|block| block.id.clone()).collect()
}

/// The bytes of the database file, with the bytes of its write-ahead log when the file
/// exists.
pub fn database_bytes(app: &App) -> Vec<u8> {
    let path = app.use_cases.store.db_path();
    let mut bytes = std::fs::read(path).unwrap();
    let wal = path.with_extension("db-wal");
    if wal.exists() {
        bytes.extend(std::fs::read(wal).unwrap());
    }
    bytes
}
