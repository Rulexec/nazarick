//! The tests of the use case `ask` and of `Api::ask` through `DirectApi` (FR-36 to FR-39),
//! on the corpus of `search_fixture`.

mod common;

use common::{App, corpus, corpus_config, open};
use nazarick_app::api::{Api, Auth, DirectApi};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{AskInput, CreateItemRequest, Operation, UpdateItemRequest};
use nazarick_core::error::ErrorCode;
use nazarick_core::model::{ItemId, Kind, RelationType};
use std::sync::Arc;

/// The answer to `question` as the human identity asks, with the kinds `kinds`.
fn ask(app: &App, question: &str, kinds: &[Kind]) -> nazarick_app::dto::AskAnswer {
    app.use_cases
        .ask(
            &Caller::HUMAN,
            AskInput {
                question: question.to_string(),
                kinds: kinds.to_vec(),
                projects: None,
                limit: None,
            },
        )
        .unwrap_or_else(|error| panic!("the ask of {question:?} fails: {error:?}"))
}

/// The kinds of the items of the answer, in the order of the answer.
fn kinds(answer: &nazarick_app::dto::AskAnswer) -> Vec<Kind> {
    answer.items.iter().map(|item| item.kind).collect()
}

/// The ids of the items of the answer.
fn ids(answer: &nazarick_app::dto::AskAnswer) -> Vec<ItemId> {
    answer.items.iter().map(|item| item.id).collect()
}

#[test]
fn ask_with_no_kinds_finds_items_of_several_kinds() {
    let app = open(corpus_config());
    let corpus = corpus(&app);

    // `infra` is in a task and in a doc.
    let answer = ask(&app, "infra", &[]);
    let mut found = kinds(&answer);
    found.sort_by_key(|kind| kind.as_str().to_string());
    assert_eq!(found, [Kind::Doc, Kind::Task], "{answer:?}");
    assert_eq!(ids(&answer).len(), 2, "{answer:?}");
    assert!(answer.fallback);
    assert_eq!(answer.fallback_reason.as_deref(), Some("no_llm"));

    // With a kind: only that kind.
    let answer = ask(&app, "infra", &[Kind::Doc]);
    assert_eq!(ids(&answer), [corpus.f.id], "{answer:?}");
}

#[test]
fn a_terminal_item_is_not_in_the_answer() {
    let app = open(corpus_config());
    let corpus = corpus(&app);

    // `logscanner` is in the items a, d and e; `d` is `Completed`.
    let answer = ask(&app, "logscanner", &[]);
    assert_eq!(ids(&answer), [corpus.e.id, corpus.a.id], "{answer:?}");
    assert_eq!(answer.blocks, 2, "{answer:?}");
    assert!(!answer.truncated);
    assert!(answer.relations.is_empty(), "{answer:?}");
}

#[test]
fn the_answer_has_the_relations_of_its_items() {
    let app = open(corpus_config());
    let corpus = corpus(&app);
    // `e` blocks `a`.
    app.use_cases
        .update_item(
            &Caller::HUMAN,
            UpdateItemRequest {
                id: corpus.e.id,
                expected_version: corpus.e.version,
                ops: vec![Operation::AddRelation {
                    type_: RelationType("blocked-by".to_string()),
                    to: corpus.a.id.to_string(),
                }],
            },
        )
        .expect("update_item adds the relation");
    // The two items are in the answer: one entry, with no item outside.
    let answer = ask(&app, "logscanner", &[]);
    assert_eq!(answer.relations.len(), 1, "{answer:?}");
    let relation = &answer.relations[0];
    assert_eq!(relation.type_.as_str(), "blocked-by");
    assert_eq!((relation.from, relation.to), (corpus.e.id.0, corpus.a.id.0));
    assert!(relation.outside.is_none());

    // One block only: one item is outside, and the answer says it.
    let mut input = AskInput {
        question: "logscanner".to_string(),
        kinds: Vec::new(),
        projects: None,
        limit: None,
    };
    input.limit = Some(1);
    let answer = app
        .use_cases
        .ask(&Caller::HUMAN, input)
        .expect("the ask with one block");
    assert!(answer.truncated);
    let relation = &answer.relations[0];
    let outside = relation.outside.as_ref().expect("the item outside");
    // The item outside is the one of `a` and `e` that is not in the answer.
    let inside: Vec<i64> = ids(&answer).iter().map(|id| id.0).collect();
    assert_eq!(inside.len(), 1, "{answer:?}");
    assert!(inside.contains(&corpus.a.id.0) || inside.contains(&corpus.e.id.0));
    assert!(!inside.contains(&outside.id), "{answer:?}");
    assert_eq!(outside.kind, Kind::Task);
    assert_eq!(
        outside.title,
        if outside.id == corpus.a.id.0 {
            "Workforce filter store"
        } else {
            "Logscanner and infra"
        }
    );
    assert!(!outside.status.as_str().is_empty());
}

#[test]
fn ask_refuses_an_empty_question_and_a_limit_of_0() {
    let app = open(corpus_config());
    corpus(&app);
    let mut input = AskInput {
        question: "  ".to_string(),
        kinds: Vec::new(),
        projects: None,
        limit: None,
    };
    let error = app
        .use_cases
        .ask(&Caller::HUMAN, input.clone())
        .expect_err("the question is empty");
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details["field"], "question");

    input.question = "infra".to_string();
    input.limit = Some(0);
    let error = app
        .use_cases
        .ask(&Caller::HUMAN, input)
        .expect_err("the limit is 0");
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    assert_eq!(error.details["field"], "limit");
}

#[test]
fn direct_api_ask_is_the_use_case() {
    let dir = tempfile::tempdir().unwrap();
    let use_cases = nazarick_app::use_cases::UseCases::open(
        &dir.path().join("nazarick.db"),
        "ada",
        None,
        corpus_config(),
        Arc::new(common::MockClock::at(common::T0)),
    )
    .unwrap();
    let api = DirectApi::new(Arc::new(use_cases));
    let item = |kind: Kind, markdown: &str| CreateItemRequest {
        kind,
        title: format!("Note of {markdown}"),
        project: None,
        status: None,
        slug: None,
        tags: None,
        fields: None,
        markdown: Some(markdown.to_string()),
        relations: None,
        gate: None,
    };
    for (kind, markdown) in [
        (Kind::Task, "The workforceFilterStore keeps the filters."),
        (Kind::Memory, "The workforce store is the same."),
    ] {
        Api::create_item(&api, &Auth::Human, item(kind, markdown))
            .expect("create_item through DirectApi");
    }
    let input = AskInput {
        question: "workforce".to_string(),
        kinds: Vec::new(),
        projects: None,
        limit: None,
    };
    let answer = Api::ask(&api, &Auth::Human, input).expect("ask through DirectApi");
    assert_eq!(kinds(&answer).len(), 2, "{answer:?}");
    assert!(answer.fallback);
}
