//! The types of the request and of the answer of a search.

use std::fmt;

use serde::de::{Deserializer, Visitor};
use serde::{Deserialize, Serialize, Serializer};

use nazarick_core::model::{BlockId, ItemId, Kind, Origin, RelatedTo, Status, StatusFilter};

/// The number of blocks in the answer of a search when the request has no `limit`.
pub const DEFAULT_LIMIT: u32 = 20;

/// The largest `limit` that a request can have.
pub const MAX_LIMIT: u32 = 100;

/// The value of `limit` when the request does not give it.
fn default_limit() -> u32 {
    DEFAULT_LIMIT
}

/// How a term of the query matched a block. The JSON forms are `exact`, `stem`,
/// `identifier`, `substring` and `typo: <word>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum How {
    /// The word of the block is the term.
    Exact,
    /// The word of the block and the term have the same stem.
    Stem,
    /// The term is equal to an identifier of the block, or to one of its parts.
    Identifier,
    /// The word of the block contains the term.
    Substring,
    /// The word of the query has no exact match and no stem match. Nazarick replaced it by the nearest word of the vocabulary, and that word matched. The data is that word of the vocabulary: `typo: logscanner` for the query `logscanr`.
    Typo(String),
}

impl Serialize for How {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            How::Exact => serializer.serialize_str("exact"),
            How::Stem => serializer.serialize_str("stem"),
            How::Identifier => serializer.serialize_str("identifier"),
            How::Substring => serializer.serialize_str("substring"),
            How::Typo(word) => serializer.serialize_str(&format!("typo: {word}")),
        }
    }
}

impl<'de> Deserialize<'de> for How {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<How, D::Error> {
        struct HowVisitor;

        impl<'de> Visitor<'de> for HowVisitor {
            type Value = How;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("`exact`, `stem`, `identifier`, `substring` or `typo: <word>`")
            }

            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<How, E> {
                match value {
                    "exact" => Ok(How::Exact),
                    "stem" => Ok(How::Stem),
                    "identifier" => Ok(How::Identifier),
                    "substring" => Ok(How::Substring),
                    other => match other.strip_prefix("typo: ") {
                        Some(word) if !word.is_empty() => Ok(How::Typo(word.to_string())),
                        Some(_) => Err(E::invalid_value(
                            serde::de::Unexpected::Str(other),
                            &"a word after `typo: `",
                        )),
                        None => Err(E::unknown_variant(
                            other,
                            &["exact", "stem", "identifier", "substring", "typo"],
                        )),
                    },
                }
            }
        }

        deserializer.deserialize_str(HowVisitor)
    }
}

/// A term of the query that matched a block, and how it matched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Matched {
    /// The term of the query, as the query has it: the word, the identifier with its joiners, or the phrase with one space between its words.
    pub term: String,
    /// How the term matched the block.
    pub how: How,
}

/// A block that matched the query.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hit {
    /// The id of the block.
    pub id: BlockId,
    /// The headings of the page above the block, from the first one. The title of the page is not in the list. The list is empty for a block that is before the first heading.
    pub heading_path: Vec<String>,
    /// The text of the block around the match.
    pub snippet: String,
    /// `true` when the snippet is shorter than the text of the block.
    pub truncated: bool,
    /// The score of the block in the ranking.
    pub score: f64,
    /// The terms of the query that matched the block, and how they matched.
    pub matched: Vec<Matched>,
    /// The gate of the block, or `None` when the block has no gate.
    pub gate: Option<String>,
    /// Who wrote the block.
    pub origin: Origin,
    /// `true` when the block has a gate and that gate is open (FR-19).
    pub phantom: bool,
    /// `true` when the block is phantom and the reader has neither the branch of the origin of the block nor the gate of the block (FR-19). The human identity has no branch and no gate, thus each phantom block is phantom for the human.
    pub phantom_for_you: bool,
}

/// The blocks of one item that matched the query.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemHits {
    /// The id of the item.
    pub id: ItemId,
    /// The kind of the item.
    pub kind: Kind,
    /// The slug of the item: kebab-case, unique in one project.
    pub slug: String,
    /// The title of the item.
    pub title: String,
    /// The status of the item.
    pub status: Status,
    /// The name of the project of the item, or `None`.
    pub project: Option<String>,
    /// The score of the item in the ranking.
    pub score: f64,
    /// The blocks of the item that matched the query.
    pub blocks: Vec<Hit>,
}

/// The answer of a search.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchResults {
    /// The items that have at least one block that matched.
    pub items: Vec<ItemHits>,
    /// The number of blocks in the answer.
    pub blocks: usize,
    /// `true` when the candidate blocks were more than `limit`.
    pub truncated: bool,
}

/// The request of a search:
/// `{query, kinds, projects?, status?, tags?, mentions?, related_to?, updated_after?, updated_before?, limit?}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchInput {
    /// The text of the query.
    pub query: String,
    /// The kinds of the items: one or more. A body without `kinds` gives an empty list, and
    /// `validate` refuses it.
    #[serde(default)]
    pub kinds: Vec<Kind>,
    /// The names of the projects of the items, or `None` for each project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projects: Option<Vec<String>>,
    /// The filter of the status of the items.
    #[serde(default)]
    pub status: StatusFilter,
    /// The tags that the items have, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    /// The mentions that the blocks have, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mentions: Option<Vec<String>>,
    /// The item of the relations, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related_to: Option<RelatedTo>,
    /// The items that changed after this date, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_after: Option<String>,
    /// The items that changed before this date, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_before: Option<String>,
    /// The maximum number of blocks in the answer: 20 by default, 100 at most.
    #[serde(default = "default_limit")]
    pub limit: u32,
}

/// The reader of a search, for the flags of FR-19. The human identity has no branch and
/// no gate.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reader {
    /// The branch of the reader, or `None` when the reader has no branch.
    pub branch: Option<String>,
    /// The gate of the reader, or `None` when the reader has no gate.
    pub gate: Option<String>,
    /// The projects whose items are not candidates for the reader: the projects that a read
    /// without an identity does not see. The list is empty for the human and for an agent.
    pub hidden_projects: Vec<String>,
}

impl Reader {
    /// The human identity.
    pub const HUMAN: Reader = Reader {
        branch: None,
        gate: None,
        hidden_projects: Vec::new(),
    };

    /// `true` when the reader has the branch `branch`.
    pub fn has_branch(&self, branch: &str) -> bool {
        self.branch.as_deref() == Some(branch)
    }

    /// `true` when the reader has the gate `gate`. `None` gives `false`: a block without a
    /// gate is not in the gate of a reader.
    pub fn has_gate(&self, gate: Option<&str>) -> bool {
        gate.is_some_and(|gate| self.gate.as_deref() == Some(gate))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    use nazarick_core::model::RelationType;

    /// A `SearchInput` with the two required fields. Each other field has its default.
    fn input_with_the_required_fields() -> SearchInput {
        SearchInput {
            query: "x".to_string(),
            kinds: vec![Kind::Task],
            projects: None,
            status: StatusFilter::Active,
            tags: None,
            mentions: None,
            related_to: None,
            updated_after: None,
            updated_before: None,
            limit: DEFAULT_LIMIT,
        }
    }

    #[test]
    fn how_has_the_five_json_forms() {
        for (how, form) in [
            (How::Exact, json!("exact")),
            (How::Stem, json!("stem")),
            (How::Identifier, json!("identifier")),
            (How::Substring, json!("substring")),
            (How::Typo("drfat".to_string()), json!("typo: drfat")),
        ] {
            assert_eq!(serde_json::to_value(&how).unwrap(), form);
            let back: How = serde_json::from_value(form).unwrap();
            assert_eq!(back, how);
        }
    }

    #[test]
    fn how_refuses_a_typo_without_a_word_and_an_unknown_text() {
        // A typo without a word.
        for form in ["typo", "typo:", "typo: "] {
            assert!(
                serde_json::from_value::<How>(json!(form)).is_err(),
                "{form} is not a form of `How`"
            );
        }

        // An unknown text, and a text that is not a string.
        for form in [
            json!("Exact"),
            json!("unknown"),
            json!("typo drfat"),
            json!(1),
        ] {
            assert!(
                serde_json::from_value::<How>(form.clone()).is_err(),
                "{form}"
            );
        }
    }

    #[test]
    fn a_search_input_with_the_required_fields_has_active_and_20_by_default() {
        let body = r#"{ "query": "x", "kinds": ["task"] }"#;
        let input: SearchInput = serde_json::from_str(body).unwrap();
        assert_eq!(
            input,
            SearchInput {
                query: "x".to_string(),
                kinds: vec![Kind::Task],
                projects: None,
                status: StatusFilter::Active,
                tags: None,
                mentions: None,
                related_to: None,
                updated_after: None,
                updated_before: None,
                limit: 20,
            }
        );
    }

    #[test]
    fn a_search_input_refuses_an_unknown_key() {
        let body = r#"{ "query": "x", "kinds": ["task"], "other": 1 }"#;
        assert!(serde_json::from_str::<SearchInput>(body).is_err());
    }

    #[test]
    fn the_json_of_a_search_input_without_optional_fields_has_four_keys_in_order() {
        let json = serde_json::to_string(&input_with_the_required_fields()).unwrap();
        assert_eq!(
            json,
            r#"{"query":"x","kinds":["task"],"status":"active","limit":20}"#
        );
    }

    #[test]
    fn a_search_input_with_each_field_keeps_its_json_form() {
        let input = SearchInput {
            query: "the cache".to_string(),
            kinds: vec![Kind::Task, Kind::Doc],
            projects: Some(vec!["work".to_string()]),
            status: StatusFilter::Only(vec![Status("Draft".to_string())]),
            tags: Some(vec!["rust".to_string()]),
            mentions: Some(vec!["nova".to_string()]),
            related_to: Some(RelatedTo {
                id: ItemId(7),
                type_: Some(RelationType("has-plan".to_string())),
            }),
            updated_after: Some("2026-01-01".to_string()),
            updated_before: Some("2026-12-31".to_string()),
            limit: 50,
        };
        let json = serde_json::to_value(&input).unwrap();
        assert_eq!(
            json,
            json!({
                "query": "the cache",
                "kinds": ["task", "doc"],
                "projects": ["work"],
                "status": ["Draft"],
                "tags": ["rust"],
                "mentions": ["nova"],
                "related_to": { "id": 7, "type": "has-plan" },
                "updated_after": "2026-01-01",
                "updated_before": "2026-12-31",
                "limit": 50,
            })
        );
        let back: SearchInput = serde_json::from_value(json).unwrap();
        assert_eq!(back, input);
    }

    #[test]
    fn a_search_input_reads_a_limit_and_refuses_a_key_that_it_does_not_know_in_related_to() {
        let body = r#"{ "query": "x", "kinds": ["doc"], "limit": 5,
            "related_to": { "id": 7 } }"#;
        let input: SearchInput = serde_json::from_str(body).unwrap();
        assert_eq!(input.limit, 5);
        assert_eq!(
            input.related_to,
            Some(RelatedTo {
                id: ItemId(7),
                type_: None
            })
        );

        let body = r#"{ "query": "x", "kinds": ["doc"],
            "related_to": { "id": 7, "relation": "has-plan" } }"#;
        assert!(serde_json::from_str::<SearchInput>(body).is_err());
    }

    #[test]
    fn search_results_with_one_item_and_one_hit_keep_the_json_form() {
        let results = SearchResults {
            items: vec![ItemHits {
                id: ItemId(7),
                kind: Kind::Task,
                slug: "a-task".to_string(),
                title: "A task".to_string(),
                status: Status("Initial".to_string()),
                project: Some("work".to_string()),
                score: 3.5,
                blocks: vec![Hit {
                    id: BlockId("abcd1234".to_string()),
                    heading_path: vec!["Plan".to_string(), "Steps".to_string()],
                    snippet: "... the cache ...".to_string(),
                    truncated: true,
                    score: 2.5,
                    matched: vec![Matched {
                        term: "cache".to_string(),
                        how: How::Exact,
                    }],
                    gate: None,
                    origin: Origin::Human,
                    phantom: false,
                    phantom_for_you: false,
                }],
            }],
            blocks: 1,
            truncated: false,
        };
        let json = serde_json::to_value(&results).unwrap();
        assert_eq!(
            json,
            json!({
                "items": [{
                    "id": 7,
                    "kind": "task",
                    "slug": "a-task",
                    "title": "A task",
                    "status": "Initial",
                    "project": "work",
                    "score": 3.5,
                    "blocks": [{
                        "id": "abcd1234",
                        "heading_path": ["Plan", "Steps"],
                        "snippet": "... the cache ...",
                        "truncated": true,
                        "score": 2.5,
                        "matched": [{ "term": "cache", "how": "exact" }],
                        "gate": null,
                        "origin": { "human": true },
                        "phantom": false,
                        "phantom_for_you": false,
                    }],
                }],
                "blocks": 1,
                "truncated": false,
            })
        );
        let back: SearchResults = serde_json::from_value(json).unwrap();
        assert_eq!(back, results);
    }

    #[test]
    fn a_hit_can_have_a_gate_and_an_agent_origin() {
        let hit = Hit {
            id: BlockId("abcd1234".to_string()),
            heading_path: Vec::new(),
            snippet: "The text".to_string(),
            truncated: false,
            score: 1.0,
            matched: vec![
                Matched {
                    term: "cach".to_string(),
                    how: How::Typo("cache".to_string()),
                },
                Matched {
                    term: "run".to_string(),
                    how: How::Substring,
                },
            ],
            gate: Some("gate-1".to_string()),
            origin: Origin::Agent {
                name: "nova".to_string(),
                workspace: "ws-one".to_string(),
                branch: "feature/x".to_string(),
            },
            phantom: true,
            phantom_for_you: true,
        };
        let json = serde_json::to_value(&hit).unwrap();
        assert_eq!(
            json,
            json!({
                "id": "abcd1234",
                "heading_path": [],
                "snippet": "The text",
                "truncated": false,
                "score": 1.0,
                "matched": [{ "term": "cach", "how": "typo: cache" }, { "term": "run", "how": "substring" }],
                "gate": "gate-1",
                "origin": { "agent": "nova", "workspace": "ws-one", "branch": "feature/x" },
                "phantom": true,
                "phantom_for_you": true,
            })
        );
        let back: Hit = serde_json::from_value(json).unwrap();
        assert_eq!(back, hit);

        // The types of the answer refuse a key that they do not know.
        assert!(serde_json::from_value::<Hit>(json!({ "id": "abcd1234", "other": 1 })).is_err());
        assert!(
            serde_json::from_value::<Matched>(json!({ "term": "cache", "how": "exact", "n": 1 }))
                .is_err()
        );
        assert!(
            serde_json::from_value::<SearchResults>(json!({ "items": [], "blocks": 0 })).is_err()
        );
    }

    #[test]
    fn the_human_reader_has_no_branch_and_no_gate() {
        assert!(Reader::HUMAN.branch.is_none());
        assert!(Reader::HUMAN.gate.is_none());
        assert!(!Reader::HUMAN.has_branch("main"));
        assert!(!Reader::HUMAN.has_gate(None));
        assert_eq!(Reader::default(), Reader::HUMAN);
    }

    #[test]
    fn a_reader_has_its_branch_and_its_gate_only() {
        let reader = Reader {
            branch: Some("feature/x".to_string()),
            gate: Some("gate-1".to_string()),
            ..Reader::HUMAN
        };
        assert!(reader.has_branch("feature/x"));
        assert!(!reader.has_branch("main"));
        assert!(reader.has_gate(Some("gate-1")));
        assert!(!reader.has_gate(Some("gate-2")));
        assert!(!reader.has_gate(None));
    }

    #[test]
    fn the_limits_are_20_by_default_and_100_at_most() {
        assert_eq!(DEFAULT_LIMIT, 20);
        assert_eq!(MAX_LIMIT, 100);
        assert_eq!(default_limit(), DEFAULT_LIMIT);
    }
}
