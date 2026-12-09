//! The corpus of the tests of `search` gives the block that a query finds.

mod common;

use common::{corpus, corpus_config, open};
use nazarick_app::caller::Caller;
use nazarick_app::dto::{How, SearchInput};
use nazarick_core::model::Kind;

#[test]
fn the_corpus_gives_the_block_of_an_exact_match() {
    let app = open(corpus_config());
    let corpus = corpus(&app);

    let results = app
        .use_cases
        .search(
            &Caller::HUMAN,
            SearchInput {
                query: "workforce".to_string(),
                kinds: vec![Kind::Task],
                ..empty()
            },
        )
        .unwrap();

    assert_eq!(results.items.len(), 1, "{results:?}");
    let item = &results.items[0];
    assert_eq!(item.id, corpus.a.id);
    assert_eq!(item.blocks.len(), 1);
    let block = &item.blocks[0];
    assert_eq!(block.id, corpus.block_at(&app, corpus.a.id, 0));
    assert_eq!(block.matched.len(), 1);
    assert_eq!(block.matched[0].how, How::Exact);
}

/// A request with no filter and the default limit.
fn empty() -> SearchInput {
    serde_json::from_str(r#"{"query":"","kinds":["task"]}"#).unwrap()
}
