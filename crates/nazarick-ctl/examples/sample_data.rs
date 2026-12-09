//! Makes the sample items of the manual checks (phase 5 and phase 10).
//!
//! This is an example, not a command of the CLI. It makes the sample items in the database
//! of the config that the argument `--config` names: items of each kind, each block kind, a
//! gated block, a block with an agent origin, a block with other times, and relations. It
//! sets no project: the config of the manual checks declares none.
//!
//! The daemon must be stopped when this example runs: the example opens the database file
//! itself, and a running daemon has a lock on it.
//!
//! ```text
//! cargo run -p nazarick-ctl --example sample_data -- --config <path to config.yaml>
//! ```
//!
//! The example prints one line per item that it makes: `#<id> <kind> <title>`. An error
//! gives `error: <message>` and the exit code 1.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use nazarick_app::caller::Caller;
use nazarick_app::clock::SystemClock;
use nazarick_app::dto::ItemFull;
use nazarick_app::dto::{
    CreateItemRequest, IdentityRequest, InsertPoint, Operation, RelationInput, UpdateItemRequest,
};
use nazarick_app::use_cases::UseCases;
use nazarick_app::use_cases::auth::authenticate;
use nazarick_core::config::Config;
use nazarick_core::error::Error;
use nazarick_core::model::{Kind, RelationType};

/// The usage message.
const USAGE: &str = "usage: cargo run -p nazarick-ctl --example sample_data -- --config <path>";

/// The exit code of an error.
const FAILURE: i32 = 1;

/// A page with each construct: a list with a nested item, a table with 2 rows, a fenced
/// code block, a quote, and a math block.
fn page(intro: &str) -> String {
    format!(
        "{intro}\n\n\
## Steps\n\n\
- Read the specification\n  - Note the open points\n- Write the plan\n\n\
| Item | State |\n| --- | --- |\n| Parser | Done |\n| Renderer | Done |\n\n\
```rust\nlet answer = 42;\n```\n\n\
> A plan that nobody reads is a document, not a plan.\n\n\
$$\nvelocity = \\frac{{distance}}{{time}}\n$$"
    )
}

/// A request of `create_item` for an item with the title `title`, the slug `slug`, the
/// fields `fields`, and the relations `relations`. The item has no project.
fn sample(
    kind: Kind,
    title: &str,
    slug: &str,
    intro: &str,
    fields: serde_json::Value,
    relations: Vec<RelationInput>,
) -> CreateItemRequest {
    CreateItemRequest {
        kind,
        title: title.to_string(),
        project: None,
        status: None,
        slug: Some(slug.to_string()),
        tags: Some(vec!["sample".to_string()]),
        fields: Some(fields.as_object().cloned().unwrap_or_default()),
        markdown: Some(page(intro)),
        relations: Some(relations),
        gate: None,
    }
}

fn relation(type_: &str, to: &ItemFull) -> RelationInput {
    RelationInput {
        type_: RelationType(type_.to_string()),
        to: to.id.0.to_string(),
    }
}

/// Makes the item of `request`, prints its line, and gives the item that it made.
fn make(cases: &UseCases, request: CreateItemRequest) -> Result<ItemFull, Error> {
    let kind = request.kind;
    let title = request.title.clone();
    let item = cases.create_item(&Caller::HUMAN, request)?;
    println!("#{} {} {}", item.id, kind.as_str(), title);
    Ok(item)
}

/// Makes the sample items. The function prints one line per item.
fn make_sample(cases: &UseCases) -> Result<(), Error> {
    use serde_json::json;

    // The items that the relations point to.
    let branch = make(
        cases,
        sample(
            Kind::Branch,
            "Branch feature/sample",
            "branch-sample",
            "The branch of the pull request of the sample.",
            json!({ "repo": "nazarick", "name": "feature/sample", "state": "open" }),
            Vec::new(),
        ),
    )?;
    let ticket = make(
        cases,
        sample(
            Kind::Ticket,
            "Ticket NAZ-2256: the sample data",
            "naz-2256",
            "A ticket that the task tracks.",
            json!({
                "key": "NAZ-2256",
                "url": "https://example.invalid/tickets/NAZ-2256",
                "state": "open"
            }),
            Vec::new(),
        ),
    )?;
    let blocker = make(
        cases,
        sample(
            Kind::Task,
            "Set up the continuous integration",
            "set-up-ci",
            "The task that blocks the main task.",
            json!({ "priority": "High" }),
            Vec::new(),
        ),
    )?;
    let doc = make(
        cases,
        sample(
            Kind::Doc,
            "Document: the format nazarick-full",
            "doc-format",
            "The document with the requirements of the format.",
            json!({ "url": "https://example.invalid/doc/format", "summary": "The file format." }),
            Vec::new(),
        ),
    )?;
    let memory = make(
        cases,
        sample(
            Kind::Memory,
            "Memory: read the plan before a change",
            "memory-read-the-plan",
            "A memory that tells when to read the plan.",
            json!({
                "when_to_read": "Before each change of a crate.",
                "code_paths": ["crates/nazarick-transfer/src"]
            }),
            Vec::new(),
        ),
    )?;
    let skill = make(
        cases,
        sample(
            Kind::Skill,
            "Skill: write a lossless test",
            "skill-lossless-test",
            "A skill that tells how to write a test of a round trip.",
            json!({ "description": "A round trip of the export.", "trigger": "lossless" }),
            vec![relation("see-also", &memory)],
        ),
    )?;
    let plan = make(
        cases,
        sample(
            Kind::Plan,
            "Plan: the export and the import",
            "plan-export",
            "The plan of the work on the transfer.",
            json!({ "phase": 5, "approved_at": "2026-11-20" }),
            vec![relation("has-requirement", &doc)],
        ),
    )?;
    let pr = make(
        cases,
        sample(
            Kind::Pr,
            "Pull request 7: the sample",
            "pr-7",
            "The pull request of the sample.",
            json!({
                "number": 7,
                "url": "https://example.invalid/pulls/7",
                "state": "open"
            }),
            vec![relation("from-branch", &branch)],
        ),
    )?;
    let task = make(
        cases,
        sample(
            Kind::Task,
            "Make the sample data",
            "make-the-sample-data",
            "The main task of the sample.",
            json!({ "priority": "Normal" }),
            vec![
                relation("has-plan", &plan),
                relation("tracks-ticket", &ticket),
                relation("on-branch", &branch),
                relation("has-pr", &pr),
                relation("blocked-by", &blocker),
                relation("see-also", &skill),
                relation("see-also", &memory),
            ],
        ),
    )?;
    // The relation `documented-in` goes from the document to the memory.
    cases.update_item(
        &Caller::HUMAN,
        UpdateItemRequest {
            id: doc.id,
            expected_version: doc.version,
            ops: vec![Operation::AddRelation {
                type_: RelationType("documented-in".to_string()),
                to: memory.id.0.to_string(),
            }],
        },
    )?;

    // One block with the times of a later change: the human replaces the introduction of
    // the memory after a pause, so that the block has its own `updated_at`.
    std::thread::sleep(Duration::from_millis(20));
    cases.update_item(
        &Caller::HUMAN,
        UpdateItemRequest {
            id: memory.id,
            expected_version: memory.version,
            ops: vec![Operation::ReplaceBlock {
                block_id: memory.blocks[0].id.clone(),
                markdown: "A memory that tells when to read the plan (revised).".to_string(),
            }],
        },
    )?;

    // One gated paragraph that an agent on a branch writes on the main task: its identity
    // takes the gate `review`, then `update_item` adds the paragraph with `insert_blocks`.
    let response = cases.identity(IdentityRequest {
        name: "agent-sample".to_string(),
        workspace: "ws-naz".to_string(),
        branch: "feature/sample".to_string(),
        project: None,
        gate: Some("review".to_string()),
    })?;
    let agent = authenticate(cases, &response.token)?;
    cases.update_item(
        &agent,
        UpdateItemRequest {
            id: task.id,
            expected_version: task.version,
            ops: vec![Operation::InsertBlocks {
                after: InsertPoint::End,
                markdown: "A proposal by an agent: add a table of the block kinds here."
                    .to_string(),
            }],
        },
    )?;
    Ok(())
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let path = match arguments.as_slice() {
        [flag, path] if flag == "--config" => PathBuf::from(path),
        _ => {
            eprintln!("error: the argument --config <path> is required.\n{USAGE}");
            std::process::exit(FAILURE);
        }
    };
    let result = Config::load(&path).and_then(|config| {
        UseCases::open_configured(config, Arc::new(SystemClock::new()), "human")
            .and_then(|cases| make_sample(&cases))
    });
    if let Err(error) = result {
        eprintln!("error: {}", error.message);
        std::process::exit(FAILURE);
    }
}
