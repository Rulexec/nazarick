//! The corpus of the tests of `search`: six items with blocks that the queries of the tests
//! find.

use std::collections::BTreeMap;

use nazarick_app::caller::Caller;
use nazarick_app::dto::{CreateItemRequest, ItemFull};
use nazarick_core::config::{Config, ProjectConfig};
use nazarick_core::model::{BlockId, Item, ItemId, Kind, Status};
use nazarick_store::repo::{blocks, items};
use serde_json::json;

use super::{App, config};

/// The items of the corpus of the tests of `search`. The block `a1` is the block at
/// position 0 of the item A, and so on.
pub struct Corpus {
    pub a: Item,
    pub b: Item,
    pub c: Item,
    pub d: Item,
    pub e: Item,
    pub f: Item,
}

impl Corpus {
    /// The ids of the items, in the order A to F.
    pub fn ids(&self) -> [ItemId; 6] {
        [
            self.a.id, self.b.id, self.c.id, self.d.id, self.e.id, self.f.id,
        ]
    }

    /// The id of the block `item` at `position`.
    pub fn block_at(&self, app: &App, item: ItemId, position: i64) -> BlockId {
        app.use_cases
            .store
            .read(|conn| blocks::list(conn, item))
            .unwrap()
            .into_iter()
            .find(|block| block.position == position)
            .unwrap_or_else(|| panic!("the item has no block at {position}"))
            .id
    }
}

/// The config of the tests of `search`: the config of the tests, with the project
/// `demo_web_app`.
pub fn corpus_config() -> Config {
    let mut projects: BTreeMap<String, ProjectConfig> = config().projects;
    projects.insert(
        "demo_web_app".to_string(),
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

/// Makes the item of the request `request`, as the human identity writes it.
fn create(app: &App, request: CreateItemRequest) -> ItemFull {
    app.use_cases.create_item(&Caller::HUMAN, request).unwrap()
}

/// The request of an item of the corpus: the kind, the slug, the title, the status and the
/// Markdown of the page. The item has no project, no tag and no field.
fn item_request(
    kind: Kind,
    slug: &str,
    title: &str,
    status: &str,
    markdown: &str,
) -> CreateItemRequest {
    CreateItemRequest {
        kind,
        title: title.to_string(),
        project: None,
        status: Some(Status(status.to_string())),
        slug: Some(slug.to_string()),
        tags: None,
        fields: None,
        markdown: Some(markdown.to_string()),
        relations: None,
        gate: None,
    }
}

/// Reads the item `id` from the store.
fn item_of(app: &App, id: ItemId) -> Item {
    app.use_cases
        .store
        .read(|conn| items::get(conn, id))
        .unwrap()
        .expect("the item is in the store")
}

/// Makes the corpus in the store of `app`, as the human identity writes it.
pub fn corpus(app: &App) -> Corpus {
    let a = create(
        app,
        item_request(
            Kind::Task,
            "corpus-a",
            "Workforce filter store",
            "Implementation",
            "The store is `workforceFilterStore` in `src/_Web/_adapters/_workforce`.\n\n\
             ## Details\n\nUse the logscanner for the range.",
        ),
    );
    let b = create(
        app,
        item_request(
            Kind::Plan,
            "corpus-b",
            "Загрузка данных",
            "Draft",
            "Записей фильтра и фильтров.\n\nThe load step waits.\n\n\
             Go to the step to load the loop.",
        ),
    );
    let mut request = item_request(
        Kind::Memory,
        "corpus-c",
        "Printer integration",
        "Active",
        "See `src/printer/api.ts` and `src/print/core.ts`.",
    );
    request.fields = Some(
        json!({
            "when_to_read": "when you touch PRINTER-2256",
            "code_paths": ["src/printer/"],
        })
        .as_object()
        .expect("an object")
        .clone(),
    );
    let c = create(app, request);
    let d = create(
        app,
        item_request(
            Kind::Task,
            "corpus-d",
            "Old logscanner work",
            "Completed",
            "The logscanner was rewritten.",
        ),
    );
    let mut request = item_request(
        Kind::Task,
        "corpus-e",
        "Logscanner and infra",
        "Implementation",
        "Logscanner and infra work.",
    );
    request.project = Some("demo_web_app".to_string());
    request.tags = Some(vec!["infra".to_string()]);
    let e = create(app, request);
    let f = create(
        app,
        item_request(
            Kind::Doc,
            "corpus-f",
            "Infra overview",
            "Active",
            "Infra overview.",
        ),
    );
    Corpus {
        a: item_of(app, a.id),
        b: item_of(app, b.id),
        c: item_of(app, c.id),
        d: item_of(app, d.id),
        e: item_of(app, e.id),
        f: item_of(app, f.id),
    }
}
