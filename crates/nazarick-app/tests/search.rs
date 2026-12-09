//! The table of tests of the plan of the search (FR-32) on the corpus of `search_fixture`.
//! Each test calls the use case `search` directly.

mod common;

use common::{App, Corpus, corpus, corpus_config, identity_request, open, with_gate};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{
    CreateItemRequest, DeleteItemRequest, How, Operation, SearchInput, SearchResults,
    UpdateItemRequest,
};
use nazarick_app::use_cases::auth::authenticate;
use nazarick_core::error::ErrorCode;
use nazarick_core::model::{
    BlockId, Identity, ItemId, Kind, RelatedTo, RelationType, StatusFilter,
};

/// The results of the query `query` for the kinds `kinds`, as the human identity searches.
fn search(app: &App, query: &str, kinds: &[Kind]) -> SearchResults {
    search_with(app, query, kinds, |input| input)
}

/// The results of the query `query` for the kinds `kinds`, after `change` sets the filters.
fn search_with(
    app: &App,
    query: &str,
    kinds: &[Kind],
    change: impl FnOnce(SearchInput) -> SearchInput,
) -> SearchResults {
    let input = SearchInput {
        query: query.to_string(),
        kinds: kinds.to_vec(),
        ..empty()
    };
    app.use_cases
        .search(&Caller::HUMAN, change(input))
        .unwrap_or_else(|error| panic!("the search of {query:?} fails: {error:?}"))
}

/// A request with no filter and the default limit.
fn empty() -> SearchInput {
    serde_json::from_str(r#"{"query":"","kinds":["task"]}"#).unwrap()
}

/// `true` when the answer has the block `block_id`.
fn has(results: &SearchResults, block_id: &BlockId) -> bool {
    results
        .items
        .iter()
        .flat_map(|item| item.blocks.iter())
        .any(|block| block.id == *block_id)
}

/// The ids of the items of the answer.
fn item_ids(results: &SearchResults) -> Vec<ItemId> {
    results.items.iter().map(|item| item.id).collect()
}

/// The hit of the block `block_id` in the answer.
fn hit<'a>(results: &'a SearchResults, block_id: &BlockId) -> &'a nazarick_search::Hit {
    results
        .items
        .iter()
        .flat_map(|item| item.blocks.iter())
        .find(|block| block.id == *block_id)
        .unwrap_or_else(|| panic!("the block {block_id} is not in the answer"))
}

/// The `how` of each term that matched the block `block_id`.
fn hows(results: &SearchResults, block_id: &BlockId) -> Vec<How> {
    hit(results, block_id)
        .matched
        .iter()
        .map(|matched| matched.how.clone())
        .collect()
}

/// A block of the corpus: `At::A(0)` is the block at position 0 of the item A.
#[derive(Clone, Copy)]
enum At {
    A(i64),
    B(i64),
    C(i64),
    D(i64),
    E(i64),
    F(i64),
}

/// The id of the block `at` of the corpus.
fn block(app: &App, corpus: &Corpus, at: At) -> BlockId {
    let (item, position) = match at {
        At::A(position) => (corpus.a.id, position),
        At::B(position) => (corpus.b.id, position),
        At::C(position) => (corpus.c.id, position),
        At::D(position) => (corpus.d.id, position),
        At::E(position) => (corpus.e.id, position),
        At::F(position) => (corpus.f.id, position),
    };
    corpus.block_at(app, item, position)
}

/// A request of `create_item` for a task with the title `title` and the page `markdown`.
fn task(title: &str, markdown: &str) -> CreateItemRequest {
    CreateItemRequest {
        kind: Kind::Task,
        title: title.to_string(),
        project: None,
        status: None,
        slug: None,
        tags: None,
        fields: None,
        markdown: Some(markdown.to_string()),
        relations: None,
        gate: None,
    }
}

#[test]
fn example_1_of_fr_32_a_part_of_a_camel_case_word() {
    let app = open(corpus_config());
    let corpus = corpus(&app);
    let a1 = block(&app, &corpus, At::A(0));

    let results = search(&app, "workforce", &[Kind::Task]);

    assert!(has(&results, &a1), "{results:?}");
    assert_eq!(hows(&results, &a1), [How::Exact]);
}

#[test]
fn example_2_of_fr_32_a_russian_stem() {
    let app = open(corpus_config());
    let corpus = corpus(&app);
    let b1 = block(&app, &corpus, At::B(0));

    let results = search(&app, "фильтр", &[Kind::Plan]);

    assert!(has(&results, &b1), "{results:?}");
    assert_eq!(hows(&results, &b1), [How::Stem]);
}

#[test]
fn example_3_of_fr_32_a_typo() {
    let app = open(corpus_config());
    let corpus = corpus(&app);
    let (a3, d1, e1) = (
        block(&app, &corpus, At::A(2)),
        block(&app, &corpus, At::D(0)),
        block(&app, &corpus, At::E(0)),
    );
    let typo = How::Typo("logscanner".to_string());

    // The default filter of the status hides the item D (Completed).
    let results = search(&app, "logscanr", &[Kind::Task]);
    assert!(has(&results, &a3), "{results:?}");
    assert!(!has(&results, &d1), "{results:?}");
    assert_eq!(hows(&results, &a3), std::slice::from_ref(&typo));

    let results = search_with(&app, "logscanr", &[Kind::Task], |input| SearchInput {
        status: StatusFilter::All,
        ..input
    });
    assert!(has(&results, &a3), "{results:?}");
    assert!(has(&results, &d1), "{results:?}");
    assert!(has(&results, &e1), "{results:?}");
    for id in [&a3, &d1, &e1] {
        assert_eq!(
            hows(&results, id),
            std::slice::from_ref(&typo),
            "{results:?}"
        );
    }
}

#[test]
fn example_4_of_fr_32_a_phrase() {
    let app = open(corpus_config());
    let corpus = corpus(&app);
    let (b2, b3) = (
        block(&app, &corpus, At::B(1)),
        block(&app, &corpus, At::B(2)),
    );

    let results = search(&app, "\"load step\"", &[Kind::Plan]);

    assert!(has(&results, &b2), "{results:?}");
    assert!(!has(&results, &b3), "{results:?}");
}

#[test]
fn example_5_of_fr_32_no_task_block_for_a_query_of_plans() {
    let app = open(corpus_config());
    let corpus = corpus(&app);

    let results = search(&app, "store", &[Kind::Plan]);

    for item in &results.items {
        assert_eq!(item.kind, Kind::Plan, "{results:?}");
    }
    for at in [At::A(0), At::A(2), At::D(0), At::E(0)] {
        assert!(!has(&results, &block(&app, &corpus, at)), "{results:?}");
    }
}

#[test]
fn example_6_of_fr_32_a_completed_item_is_hidden() {
    let app = open(corpus_config());
    let corpus = corpus(&app);
    let d1 = block(&app, &corpus, At::D(0));

    let results = search(&app, "logscanner", &[Kind::Task]);

    assert!(!has(&results, &d1), "{results:?}");
    assert!(!item_ids(&results).contains(&corpus.d.id), "{results:?}");
}

#[test]
fn a_title_match_scores_above_a_body_match() {
    let app = open(corpus_config());
    let corpus = corpus(&app);
    let c1 = block(&app, &corpus, At::C(0));

    let results = search(&app, "printer", &[Kind::Memory]);

    assert!(has(&results, &c1), "{results:?}");
    let title_score = hit(&results, &c1).score;
    assert!(title_score > 4.9, "the score is {title_score}");

    // The same word in the body of another memory gives the score of a body match.
    let other = app
        .use_cases
        .create_item(
            &Caller::HUMAN,
            CreateItemRequest {
                kind: Kind::Memory,
                ..task("Other title", "The printer is here.")
            },
        )
        .unwrap();
    let body = corpus.block_at(&app, other.id, 0);
    let results = search(&app, "printer", &[Kind::Memory]);
    let body_score = hit(&results, &body).score;
    assert!(body_score < 2.0, "the score is {body_score}");
}

#[test]
fn a_path_is_an_identifier() {
    let app = open(corpus_config());
    let corpus = corpus(&app);
    let c1 = block(&app, &corpus, At::C(0));

    let results = search(&app, "src/printer/api.ts", &[Kind::Memory]);

    assert!(has(&results, &c1), "{results:?}");
    assert_eq!(hows(&results, &c1), [How::Identifier]);
}

#[test]
fn a_path_prefix_matches_a_part_of_the_identifiers() {
    let app = open(corpus_config());
    let corpus = corpus(&app);
    let c1 = block(&app, &corpus, At::C(0));

    // The prefix of a path matches a part of the identifiers of the block, and that match
    // comes before the match of the substring tier.
    let results = search(&app, "src/print/", &[Kind::Memory]);

    assert!(has(&results, &c1), "{results:?}");
    assert_eq!(hows(&results, &c1), [How::Identifier]);
}

#[test]
fn a_prefix_of_a_word_is_a_substring() {
    let app = open(corpus_config());
    let corpus = corpus(&app);
    let a3 = block(&app, &corpus, At::A(2));

    let results = search(&app, "logsc", &[Kind::Task]);

    assert!(has(&results, &a3), "{results:?}");
    assert_eq!(hows(&results, &a3), [How::Substring]);
}

#[test]
fn a_short_word_is_exact_and_gives_no_error() {
    let app = open(corpus_config());
    let corpus = corpus(&app);
    let b3 = block(&app, &corpus, At::B(2));

    let results = search(&app, "go", &[Kind::Plan]);

    assert!(has(&results, &b3), "{results:?}");
    assert_eq!(hows(&results, &b3), [How::Exact]);
}

#[test]
fn the_typo_rules() {
    let app = open(corpus_config());
    let corpus = corpus(&app);
    let (a1, a3, b1) = (
        block(&app, &corpus, At::A(0)),
        block(&app, &corpus, At::A(2)),
        block(&app, &corpus, At::B(0)),
    );

    // 8 characters or more: a substitution at distance 2.
    assert_eq!(
        hows(&search(&app, "logscanr", &[Kind::Task]), &a3),
        [How::Typo("logscanner".to_string())]
    );

    // 4 to 7 characters: no substitution, because `logscan` is at distance 2 from
    // `logscanner`. The substring tier still finds the word.
    let results = search(&app, "logscan", &[Kind::Task]);
    assert!(has(&results, &a3), "{results:?}");
    assert_eq!(hows(&results, &a3), [How::Substring]);

    // 4 characters: `stor` is at distance 1 from `store`.
    let results = search(&app, "stor", &[Kind::Task]);
    assert!(has(&results, &a1), "{results:?}");
    assert_eq!(hows(&results, &a1), [How::Typo("store".to_string())]);

    // A word with a stem match gets no substitution: `фильтру` is not in B1, and its
    // stem is the stem of `фильтра`.
    assert_eq!(
        hows(&search(&app, "фильтру", &[Kind::Plan]), &b1),
        [How::Stem]
    );

    // 3 characters: no substitution. `lgs` finds nothing, and no answer has a typo.
    let results = search(&app, "lgs", &[Kind::Task]);
    assert!(results.items.is_empty(), "{results:?}");

    // A phrase gets no substitution: `logscanr` in a phrase finds nothing.
    let results = search(&app, "\"logscanr range\"", &[Kind::Task]);
    assert!(results.items.is_empty(), "{results:?}");
}

#[test]
fn the_filters() {
    let app = open(corpus_config());
    let corpus = corpus(&app);
    let (c, e, f) = (corpus.c.id, corpus.e.id, corpus.f.id);

    // A kind with a tag.
    let results = search_with(&app, "infra", &[Kind::Task], |input| SearchInput {
        tags: Some(vec!["infra".to_string()]),
        ..input
    });
    assert_eq!(item_ids(&results), [e], "{results:?}");

    // A project.
    let results = search_with(&app, "infra", &[Kind::Task], |input| SearchInput {
        projects: Some(vec!["demo_web_app".to_string()]),
        ..input
    });
    assert_eq!(item_ids(&results), [e], "{results:?}");

    // A mention through `code_paths`.
    let results = search_with(&app, "core", &[Kind::Memory], |input| SearchInput {
        mentions: Some(vec!["src/printer/".to_string()]),
        ..input
    });
    assert_eq!(item_ids(&results), [c], "{results:?}");

    // A mention through a block.
    let results = search_with(&app, "core", &[Kind::Memory], |input| SearchInput {
        mentions: Some(vec!["src/print/core.ts".to_string()]),
        ..input
    });
    assert_eq!(item_ids(&results), [c], "{results:?}");

    // A relation: the schema of the tests has the type `see-also`.
    app.use_cases
        .update_item(
            &Caller::HUMAN,
            UpdateItemRequest {
                id: e,
                expected_version: corpus.e.version,
                ops: vec![Operation::AddRelation {
                    type_: RelationType("see-also".to_string()),
                    to: f.to_string(),
                }],
            },
        )
        .unwrap();
    let results = search_with(&app, "overview", &[Kind::Doc], |input| SearchInput {
        related_to: Some(RelatedTo { id: e, type_: None }),
        ..input
    });
    assert_eq!(item_ids(&results), [f], "{results:?}");

    // A date in the future.
    let results = search_with(&app, "overview", &[Kind::Doc], |input| SearchInput {
        updated_after: Some("2100-01-01T00:00:00.000Z".to_string()),
        ..input
    });
    assert!(results.items.is_empty(), "{results:?}");
}

#[test]
fn the_limit() {
    let app = open(corpus_config());
    corpus(&app);
    for n in 1..=30 {
        app.use_cases
            .create_item(
                &Caller::HUMAN,
                task(
                    &format!("Limit task {n}"),
                    &format!("The limit word {n} is here."),
                ),
            )
            .unwrap();
    }

    let results = search_with(&app, "limit", &[Kind::Task], |input| SearchInput {
        limit: 20,
        ..input
    });
    assert_eq!(results.blocks, 20, "{results:?}");
    assert!(results.truncated, "{results:?}");

    let results = search_with(&app, "limit", &[Kind::Task], |input| SearchInput {
        limit: 1000,
        ..input
    });
    assert!(results.blocks <= 100, "{}", results.blocks);
    assert!(!results.truncated, "{results:?}");

    let error = app
        .use_cases
        .search(
            &Caller::HUMAN,
            SearchInput {
                limit: 0,
                ..empty()
            },
        )
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
}

#[test]
fn the_errors() {
    let app = open(corpus_config());
    corpus(&app);

    // No kind: the answer has the list of the kinds.
    let error = app
        .use_cases
        .search(
            &Caller::HUMAN,
            SearchInput {
                kinds: Vec::new(),
                ..empty()
            },
        )
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    let kinds = error.details["kinds"]
        .as_array()
        .unwrap_or_else(|| panic!("no list of kinds: {error:?}"));
    assert_eq!(kinds.len(), 8, "{error:?}");

    // An empty query, a query with only spaces, a query with only punctuation, and `""`.
    for query in ["", "   ", "... ---", "\"\""] {
        let error = app
            .use_cases
            .search(
                &Caller::HUMAN,
                SearchInput {
                    query: query.to_string(),
                    kinds: vec![Kind::Task],
                    ..empty()
                },
            )
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument, "{query:?}");
    }
}

#[test]
fn the_flags_of_a_block_with_a_gate() {
    let app = open(corpus_config());
    corpus(&app);

    // Agent A on the branch `feature` with the gate `g1` creates a task with one block.
    let ask = with_gate(identity_request("writer", "ws-naz", "feature"), "g1");
    let response = app.use_cases.identity(ask).unwrap();
    let writer = authenticate(&app.use_cases, &response.token).unwrap();
    let item = app
        .use_cases
        .create_item(&writer, task("Flagged", "The flagword block."))
        .unwrap();
    let block_id = item.blocks[0].id.clone();

    // The human has no branch and no gate.
    let results = search(&app, "flagword", &[Kind::Task]);
    let found = hit(&results, &block_id);
    assert!(found.phantom, "{found:?}");
    assert!(found.phantom_for_you, "{found:?}");

    // An agent on the same branch with another open gate has the branch of the block.
    let reader = Caller::agent(Identity {
        id: 2,
        name: "reader".to_string(),
        workspace: "ws-naz".to_string(),
        project: None,
        branch: Some("feature".to_string()),
        gate: Some("g2".to_string()),
    });
    let results = app
        .use_cases
        .search(
            &reader,
            SearchInput {
                query: "flagword".to_string(),
                kinds: vec![Kind::Task],
                ..empty()
            },
        )
        .unwrap();
    let found = hit(&results, &block_id);
    assert!(found.phantom, "{found:?}");
    assert!(!found.phantom_for_you, "{found:?}");
}

#[test]
fn a_deleted_item_is_not_in_the_result() {
    let app = open(corpus_config());
    let corpus = corpus(&app);
    let f1 = block(&app, &corpus, At::F(0));
    let f = corpus.f;

    // Before the deletion, the query finds the block.
    let results = search(&app, "overview", &[Kind::Doc]);
    assert!(has(&results, &f1), "{results:?}");

    app.use_cases
        .delete_item(
            &Caller::HUMAN,
            DeleteItemRequest {
                id: f.id,
                expected_version: f.version,
            },
        )
        .unwrap();

    let results = search(&app, "overview", &[Kind::Doc]);
    assert!(!has(&results, &f1), "{results:?}");

    let results = search(&app, "overview", &[Kind::Doc]);
    assert!(results.items.is_empty(), "{results:?}");
    let results = search_with(&app, "overview", &[Kind::Doc], |input| SearchInput {
        status: StatusFilter::All,
        ..input
    });
    assert!(results.items.is_empty(), "{results:?}");
}
