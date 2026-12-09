//! The types of the model of Nazarick.
//!
//! The statuses keep the names of the specification, for example `Initial` and `PR`. Each other
//! JSON name is in snake_case. An item id is a JSON number, and a block id is a JSON string.

use std::fmt;

use serde::de::{SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// The kind of an item. The eight kinds are built in (FR-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Task,
    Plan,
    Ticket,
    Branch,
    Pr,
    Memory,
    Skill,
    Doc,
}

impl Kind {
    /// The eight kinds, in the order of FR-2.
    pub const ALL: [Kind; 8] = [
        Kind::Task,
        Kind::Plan,
        Kind::Ticket,
        Kind::Branch,
        Kind::Pr,
        Kind::Memory,
        Kind::Skill,
        Kind::Doc,
    ];

    /// The JSON name of the kind.
    pub fn as_str(&self) -> &'static str {
        match self {
            Kind::Task => "task",
            Kind::Plan => "plan",
            Kind::Ticket => "ticket",
            Kind::Branch => "branch",
            Kind::Pr => "pr",
            Kind::Memory => "memory",
            Kind::Skill => "skill",
            Kind::Doc => "doc",
        }
    }

    /// The kind with the JSON name, or `None` when the name is not a kind.
    pub fn parse(name: &str) -> Option<Kind> {
        Kind::ALL.iter().copied().find(|kind| kind.as_str() == name)
    }
}

/// The id of an item. Nazarick assigns the id. It never changes, and it is never reused.
/// The JSON form is a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ItemId(pub i64);

impl fmt::Display for ItemId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The id of a block: 8 characters that agree with `^[a-z][a-z0-9]{7}$` (decision 14 of the
/// grand plan). The JSON form is a string.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BlockId(pub String);

impl BlockId {
    /// The text of the id.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BlockId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The kind of a block (FR-4). The separator row of a table is not a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    /// A heading, at any level.
    Heading,
    /// A paragraph.
    Paragraph,
    /// A list item, at any depth of nesting.
    ListItem,
    /// A row of a table. The header row holds the header line and the separator line.
    TableRow,
    /// A fenced code block, whole.
    CodeBlock,
    /// A paragraph in a blockquote, and each construct in a blockquote.
    Quote,
    /// A math block, whole.
    Math,
    /// An HTML block, whole. A thematic break is an HTML block.
    Html,
}

impl BlockKind {
    /// The JSON name of the kind.
    pub fn as_str(&self) -> &'static str {
        match self {
            BlockKind::Heading => "heading",
            BlockKind::Paragraph => "paragraph",
            BlockKind::ListItem => "list_item",
            BlockKind::TableRow => "table_row",
            BlockKind::CodeBlock => "code_block",
            BlockKind::Quote => "quote",
            BlockKind::Math => "math",
            BlockKind::Html => "html",
        }
    }

    /// The kind with the JSON name, or `None` when the name is not a kind of block.
    pub fn parse(name: &str) -> Option<BlockKind> {
        match name {
            "heading" => Some(BlockKind::Heading),
            "paragraph" => Some(BlockKind::Paragraph),
            "list_item" => Some(BlockKind::ListItem),
            "table_row" => Some(BlockKind::TableRow),
            "code_block" => Some(BlockKind::CodeBlock),
            "quote" => Some(BlockKind::Quote),
            "math" => Some(BlockKind::Math),
            "html" => Some(BlockKind::Html),
            _ => None,
        }
    }
}

/// The empty space between a block and the previous block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gap {
    /// No empty line.
    Newline,
    /// One or more empty lines.
    Blank,
    /// An empty line between two quote paragraphs of the same blockquote.
    Quote,
}

impl Gap {
    /// The JSON name of the gap.
    pub fn as_str(&self) -> &'static str {
        match self {
            Gap::Newline => "newline",
            Gap::Blank => "blank",
            Gap::Quote => "quote",
        }
    }

    /// The gap with the JSON name, or `None` when the name is not a gap.
    pub fn parse(name: &str) -> Option<Gap> {
        match name {
            "newline" => Some(Gap::Newline),
            "blank" => Some(Gap::Blank),
            "quote" => Some(Gap::Quote),
            _ => None,
        }
    }
}

/// The state of a gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GateState {
    /// The gate is open: the content of the block is not in trunk.
    Open,
    /// The gate is released.
    Released,
    /// The gate is discarded.
    Discarded,
    /// The gate is merged.
    Merged,
}

impl GateState {
    /// The JSON name of the state.
    pub fn as_str(&self) -> &'static str {
        match self {
            GateState::Open => "open",
            GateState::Released => "released",
            GateState::Discarded => "discarded",
            GateState::Merged => "merged",
        }
    }

    /// The state with the JSON name, or `None` when the name is not a state of a gate.
    pub fn parse(name: &str) -> Option<GateState> {
        match name {
            "open" => Some(GateState::Open),
            "released" => Some(GateState::Released),
            "discarded" => Some(GateState::Discarded),
            "merged" => Some(GateState::Merged),
            _ => None,
        }
    }
}

/// The status of an item. The name keeps the form of the specification, for example `Initial`
/// and `PR` (decision 13 of the grand plan). The JSON form is a string.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Status(pub String);

impl Status {
    /// The name of the status.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The filter of the status of `list_items` and of `search`. The JSON forms are `"active"`,
/// `"all"` and a list of statuses, for example `["Draft", "PR"]`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum StatusFilter {
    /// The status is not terminal and the item is not deleted (the default).
    #[default]
    Active,
    /// Each item.
    All,
    /// Only the items with one of the statuses.
    Only(Vec<Status>),
}

impl Serialize for StatusFilter {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            StatusFilter::Active => serializer.serialize_str("active"),
            StatusFilter::All => serializer.serialize_str("all"),
            StatusFilter::Only(statuses) => statuses.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for StatusFilter {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<StatusFilter, D::Error> {
        struct StatusFilterVisitor;

        impl<'de> Visitor<'de> for StatusFilterVisitor {
            type Value = StatusFilter;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("`active`, `all` or a list of statuses")
            }

            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<StatusFilter, E> {
                match value {
                    "active" => Ok(StatusFilter::Active),
                    "all" => Ok(StatusFilter::All),
                    other => Err(E::unknown_variant(other, &["active", "all"])),
                }
            }

            fn visit_seq<A: SeqAccess<'de>>(self, sequence: A) -> Result<StatusFilter, A::Error> {
                let statuses = Vec::<Status>::deserialize(
                    serde::de::value::SeqAccessDeserializer::new(sequence),
                )?;
                Ok(StatusFilter::Only(statuses))
            }
        }

        deserializer.deserialize_any(StatusFilterVisitor)
    }
}

/// The origin of a block: who wrote it (FR-4).
///
/// The JSON forms are `{"human": true}`, `{"import": "<source>"}` and
/// `{"agent": "<name>", "workspace": "<ws>", "branch": "<branch>"}`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Origin {
    /// A human wrote the block.
    Human,
    /// An import wrote the block.
    Import { source: String },
    /// An agent wrote the block.
    Agent {
        name: String,
        workspace: String,
        branch: String,
    },
}

impl Origin {
    /// The JSON name of the variant: `human`, `import` or `agent`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Origin::Human => "human",
            Origin::Import { .. } => "import",
            Origin::Agent { .. } => "agent",
        }
    }
}

/// The JSON forms of `Origin`. The derive of serde makes the untagged forms, and each variant
/// has the one key that the phase plan gives.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum OriginForm {
    Human {
        human: bool,
    },
    Import {
        import: String,
    },
    Agent {
        agent: String,
        workspace: String,
        branch: String,
    },
}

impl Serialize for Origin {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeMap;

        let mut map = serializer.serialize_map(None)?;
        match self {
            Origin::Human => map.serialize_entry("human", &true)?,
            Origin::Import { source } => map.serialize_entry("import", source)?,
            Origin::Agent {
                name,
                workspace,
                branch,
            } => {
                map.serialize_entry("agent", name)?;
                map.serialize_entry("workspace", workspace)?;
                map.serialize_entry("branch", branch)?;
            }
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for Origin {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Ok(match OriginForm::deserialize(deserializer)? {
            OriginForm::Human { .. } => Origin::Human,
            OriginForm::Import { import } => Origin::Import { source: import },
            OriginForm::Agent {
                agent,
                workspace,
                branch,
            } => Origin::Agent {
                name: agent,
                workspace,
                branch,
            },
        })
    }
}

/// The type of the value of a field. The types with data have the JSON forms
/// `{"enum": {"values": [...]}}` and `{"list": <type>}`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    /// A text.
    Text,
    /// An integer.
    Integer,
    /// A number.
    Number,
    /// A date.
    Date,
    /// One of the values.
    Enum { values: Vec<String> },
    /// A URL.
    Url,
    /// A reference to an item.
    ItemRef,
    /// A list of values of the inner type.
    List(Box<FieldType>),
}

impl FieldType {
    /// The JSON name of the type.
    pub fn as_str(&self) -> &'static str {
        match self {
            FieldType::Text => "text",
            FieldType::Integer => "integer",
            FieldType::Number => "number",
            FieldType::Date => "date",
            FieldType::Enum { .. } => "enum",
            FieldType::Url => "url",
            FieldType::ItemRef => "item_ref",
            FieldType::List(_) => "list",
        }
    }

    /// The type with the JSON name, or `None` when the name is not a type. The types `enum`
    /// and `list` carry data, thus a name alone does not give them.
    pub fn parse(name: &str) -> Option<FieldType> {
        match name {
            "text" => Some(FieldType::Text),
            "integer" => Some(FieldType::Integer),
            "number" => Some(FieldType::Number),
            "date" => Some(FieldType::Date),
            "url" => Some(FieldType::Url),
            "item_ref" => Some(FieldType::ItemRef),
            _ => None,
        }
    }
}

/// The type of a relation: the name of a built-in type (FR-6) or of a custom type of the
/// config (FR-8). The type is not a closed enum, thus the schema validates the name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RelationType(pub String);

impl RelationType {
    /// The name of the type.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RelationType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The item of `related_to` in `list_items` and in `search`: `{id, type?}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelatedTo {
    /// The id of the item.
    pub id: ItemId,
    /// The type of the relation, or `None` for a relation of any type. The JSON name is
    /// `type`.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<RelationType>,
}

/// An item: one record (FR-3).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Item {
    /// The id. Nazarick assigns it. It never changes, and it is never reused.
    pub id: ItemId,
    /// The kind of the item.
    pub kind: Kind,
    /// The slug: kebab-case, unique in one project, changeable.
    pub slug: String,
    /// The title.
    pub title: String,
    /// The name of a configured project, or `None`.
    pub project: Option<String>,
    /// The status.
    pub status: Status,
    /// The tags.
    pub tags: Vec<String>,
    /// The values of the fields of the kind (FR-7, FR-8).
    pub fields: Map<String, Value>,
    /// The name of the import source, `stub`, or `None`.
    pub source: Option<String>,
    /// The version. It starts at 1, and it has one more on each change.
    pub version: i64,
    /// The time of the creation, in RFC 3339 in UTC.
    pub created_at: String,
    /// The time of the last change, in RFC 3339 in UTC.
    pub updated_at: String,
    /// The time of the deletion, in RFC 3339 in UTC, or `None`.
    pub deleted_at: Option<String>,
    /// The count of the tokens of the page of the item, in the format `markdown` of
    /// `get_item`. The store computes the count after each write of the blocks: a caller
    /// never sets it. The count is not in the JSON of an item, thus the snapshots of the
    /// history do not have it, and an item that comes from a snapshot has 0.
    #[serde(skip)]
    pub token_count: i64,
}

/// A block: the smallest unit of the content of a page (FR-4).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Block {
    /// The id of the block.
    pub id: BlockId,
    /// The id of the item that has the block on its page.
    pub item_id: ItemId,
    /// The position of the block on the page, from 0.
    pub position: i64,
    /// The kind of the block.
    pub kind: BlockKind,
    /// The empty space before the block.
    pub gap_before: Gap,
    /// The markup of the block, with its indentation.
    pub markdown: String,
    /// The label of the gate of the block, or `None`.
    pub gate: Option<String>,
    /// Who wrote the block.
    pub origin: Origin,
    /// The time of the creation, in RFC 3339 in UTC.
    pub created_at: String,
    /// The time of the last change, in RFC 3339 in UTC.
    pub updated_at: String,
}

/// A typed link from one item to another (FR-6).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Relation {
    /// The id of the item that starts the relation.
    pub from: ItemId,
    /// The type of the relation.
    #[serde(rename = "type")]
    pub type_: RelationType,
    /// The id of the item that the relation points to.
    pub to: ItemId,
}

/// The work context of one caller (FR-20): an agent, or the human identity.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Identity {
    /// The id of the identity.
    pub id: i64,
    /// The name of the agent, or of the human identity.
    pub name: String,
    /// The workspace.
    pub workspace: String,
    /// The name of the project, or `None`.
    pub project: Option<String>,
    /// The branch. The human identity has no branch.
    pub branch: Option<String>,
    /// The label of the gate that the identity picked. The human identity has no gate.
    pub gate: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Serializes a value to JSON and reads it back: the result is equal to the value.
    fn keeps_json_form<T>(value: T)
    where
        T: Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
    {
        let json = serde_json::to_value(&value).unwrap();
        let back: T = serde_json::from_value(json).unwrap();
        assert_eq!(back, value);
    }

    #[test]
    fn kind_has_the_eight_names_in_snake_case() {
        let names = [
            "task", "plan", "ticket", "branch", "pr", "memory", "skill", "doc",
        ];
        assert_eq!(Kind::ALL.len(), names.len());
        for (kind, name) in Kind::ALL.iter().zip(names) {
            assert_eq!(kind.as_str(), name);
            assert_eq!(Kind::parse(name), Some(*kind));
            assert_eq!(serde_json::to_value(kind).unwrap(), json!(name));
            keeps_json_form(*kind);
        }
        assert_eq!(Kind::parse("Pr"), None);
        assert_eq!(Kind::parse(""), None);
    }

    #[test]
    fn an_item_id_is_a_json_number_and_a_block_id_is_a_json_string() {
        assert_eq!(serde_json::to_value(ItemId(42)).unwrap(), json!(42));
        assert_eq!(ItemId(42).to_string(), "42");
        assert_eq!(
            serde_json::to_value(BlockId("abcd1234".to_string())).unwrap(),
            json!("abcd1234")
        );
        assert_eq!(BlockId("abcd1234".to_string()).as_str(), "abcd1234");
        assert_eq!(BlockId("abcd1234".to_string()).to_string(), "abcd1234");
        keeps_json_form(ItemId(42));
        keeps_json_form(BlockId("abcd1234".to_string()));
    }

    #[test]
    fn a_status_keeps_the_name_of_the_specification() {
        let status = Status("Initial".to_string());
        assert_eq!(serde_json::to_value(&status).unwrap(), json!("Initial"));
        assert_eq!(status.as_str(), "Initial");
        assert_eq!(status.to_string(), "Initial");
        assert_eq!(
            Status("PR".to_string()),
            serde_json::from_value(json!("PR")).unwrap()
        );
        keeps_json_form(status);
    }

    #[test]
    fn the_status_filter_has_the_three_json_forms() {
        for (filter, form) in [
            (StatusFilter::Active, json!("active")),
            (StatusFilter::All, json!("all")),
            (
                StatusFilter::Only(vec![Status("Draft".to_string())]),
                json!(["Draft"]),
            ),
        ] {
            assert_eq!(serde_json::to_value(&filter).unwrap(), form);
            let back: StatusFilter = serde_json::from_value(form).unwrap();
            assert_eq!(back, filter);
        }
        assert_eq!(StatusFilter::default(), StatusFilter::Active);
        assert!(
            serde_json::from_value::<StatusFilter>(json!("Active")).is_err(),
            "the names are in snake_case"
        );
        assert!(serde_json::from_value::<StatusFilter>(json!({})).is_err());
    }

    #[test]
    fn a_relation_type_is_a_json_string() {
        let relation_type = RelationType("has-plan".to_string());
        assert_eq!(
            serde_json::to_value(&relation_type).unwrap(),
            json!("has-plan")
        );
        assert_eq!(relation_type.as_str(), "has-plan");
        assert_eq!(relation_type.to_string(), "has-plan");
        keeps_json_form(relation_type);
    }

    #[test]
    fn related_to_has_an_id_and_an_optional_type() {
        let any_type = RelatedTo {
            id: ItemId(7),
            type_: None,
        };
        assert_eq!(serde_json::to_value(&any_type).unwrap(), json!({ "id": 7 }));
        assert_eq!(
            serde_json::from_value::<RelatedTo>(json!({ "id": 7 })).unwrap(),
            any_type
        );

        let one_type = RelatedTo {
            id: ItemId(7),
            type_: Some(RelationType("has-plan".to_string())),
        };
        assert_eq!(
            serde_json::to_value(&one_type).unwrap(),
            json!({ "id": 7, "type": "has-plan" })
        );
        assert_eq!(
            serde_json::from_value::<RelatedTo>(json!({ "id": 7, "type": "has-plan" })).unwrap(),
            one_type
        );
        assert_eq!(
            serde_json::from_value::<RelatedTo>(json!({ "id": 7, "type": null })).unwrap(),
            any_type,
            "`type` accepts `null`"
        );

        // The id is necessary, and the type refuses a key that it does not know.
        assert!(serde_json::from_value::<RelatedTo>(json!({ "type": "has-plan" })).is_err());
        assert!(serde_json::from_value::<RelatedTo>(json!({ "id": 7, "relation": "x" })).is_err());
    }

    #[test]
    fn block_kind_gap_and_gate_state_have_snake_case_names() {
        let block_kinds = [
            (BlockKind::Heading, "heading"),
            (BlockKind::Paragraph, "paragraph"),
            (BlockKind::ListItem, "list_item"),
            (BlockKind::TableRow, "table_row"),
            (BlockKind::CodeBlock, "code_block"),
            (BlockKind::Quote, "quote"),
            (BlockKind::Math, "math"),
            (BlockKind::Html, "html"),
        ];
        for (kind, name) in block_kinds {
            assert_eq!(kind.as_str(), name);
            assert_eq!(BlockKind::parse(name), Some(kind));
            assert_eq!(serde_json::to_value(kind).unwrap(), json!(name));
            keeps_json_form(kind);
        }
        assert_eq!(BlockKind::parse("Heading"), None);

        let gaps = [
            (Gap::Newline, "newline"),
            (Gap::Blank, "blank"),
            (Gap::Quote, "quote"),
        ];
        for (gap, name) in gaps {
            assert_eq!(gap.as_str(), name);
            assert_eq!(Gap::parse(name), Some(gap));
            assert_eq!(serde_json::to_value(gap).unwrap(), json!(name));
            keeps_json_form(gap);
        }
        assert_eq!(Gap::parse("NEWLINE"), None);

        let states = [
            (GateState::Open, "open"),
            (GateState::Released, "released"),
            (GateState::Discarded, "discarded"),
            (GateState::Merged, "merged"),
        ];
        for (state, name) in states {
            assert_eq!(state.as_str(), name);
            assert_eq!(GateState::parse(name), Some(state));
            assert_eq!(serde_json::to_value(state).unwrap(), json!(name));
            keeps_json_form(state);
        }
        assert_eq!(GateState::parse("Open"), None);
    }

    #[test]
    fn origin_has_the_three_json_forms() {
        let human = Origin::Human;
        let import = Origin::Import {
            source: "work".to_string(),
        };
        let agent = Origin::Agent {
            name: "nova".to_string(),
            workspace: "ws-one".to_string(),
            branch: "feature/x".to_string(),
        };

        assert_eq!(
            serde_json::to_value(&human).unwrap(),
            json!({ "human": true })
        );
        assert_eq!(
            serde_json::to_value(&import).unwrap(),
            json!({ "import": "work" })
        );
        assert_eq!(
            serde_json::to_value(&agent).unwrap(),
            json!({
                "agent": "nova",
                "workspace": "ws-one",
                "branch": "feature/x",
            })
        );
        assert_eq!(
            serde_json::to_string(&agent).unwrap(),
            r#"{"agent":"nova","workspace":"ws-one","branch":"feature/x"}"#
        );

        assert_eq!(
            serde_json::from_value::<Origin>(json!({ "human": true })).unwrap(),
            human
        );
        assert_eq!(
            serde_json::from_value::<Origin>(json!({ "import": "work" })).unwrap(),
            import
        );
        assert_eq!(
            serde_json::from_value::<Origin>(json!({
                "agent": "nova",
                "workspace": "ws-one",
                "branch": "feature/x",
            }))
            .unwrap(),
            agent
        );
        assert!(serde_json::from_value::<Origin>(json!({ "unknown": 1 })).is_err());
        assert!(serde_json::from_value::<Origin>(json!("human")).is_err());

        assert_eq!(human.as_str(), "human");
        assert_eq!(import.as_str(), "import");
        assert_eq!(agent.as_str(), "agent");
        keeps_json_form(human);
        keeps_json_form(import);
        keeps_json_form(agent);
    }

    #[test]
    fn field_type_has_snake_case_names() {
        let simple = [
            (FieldType::Text, "text"),
            (FieldType::Integer, "integer"),
            (FieldType::Number, "number"),
            (FieldType::Date, "date"),
            (FieldType::Url, "url"),
            (FieldType::ItemRef, "item_ref"),
        ];
        for (field_type, name) in simple {
            assert_eq!(field_type.as_str(), name);
            assert_eq!(FieldType::parse(name), Some(field_type.clone()));
            assert_eq!(serde_json::to_value(&field_type).unwrap(), json!(name));
            keeps_json_form(field_type);
        }

        let list = FieldType::List(Box::new(FieldType::Text));
        assert_eq!(list.as_str(), "list");
        assert_eq!(
            serde_json::to_value(&list).unwrap(),
            json!({ "list": "text" })
        );
        assert_eq!(FieldType::parse("list"), None);
        keeps_json_form(list);

        let enum_type = FieldType::Enum {
            values: vec!["High".to_string(), "Normal".to_string(), "Low".to_string()],
        };
        assert_eq!(enum_type.as_str(), "enum");
        assert_eq!(
            serde_json::to_value(&enum_type).unwrap(),
            json!({ "enum": { "values": ["High", "Normal", "Low"] } })
        );
        assert_eq!(FieldType::parse("enum"), None);
        keeps_json_form(enum_type);
    }

    #[test]
    fn item_block_relation_and_identity_keep_their_parts_in_json() {
        let item = Item {
            id: ItemId(7),
            kind: Kind::Task,
            slug: "fix-login".to_string(),
            title: "Fix the login".to_string(),
            project: Some("demo_web_app".to_string()),
            status: Status("Initial".to_string()),
            tags: vec!["auth".to_string()],
            fields: Map::new(),
            source: None,
            version: 1,
            created_at: "2026-11-26T10:00:00Z".to_string(),
            updated_at: "2026-11-26T10:00:00Z".to_string(),
            deleted_at: None,
            token_count: 0,
        };
        keeps_json_form(item.clone());
        assert_eq!(serde_json::to_value(&item).unwrap()["id"], json!(7));
        // The count of the tokens is not a part of the JSON of an item.
        let mut counted = item.clone();
        counted.token_count = 57;
        let json = serde_json::to_value(&counted).unwrap();
        assert!(json.get("token_count").is_none());
        let back: Item = serde_json::from_value(json).unwrap();
        assert_eq!(back.token_count, 0);

        let block = Block {
            id: BlockId("abcd1234".to_string()),
            item_id: ItemId(7),
            position: 0,
            kind: BlockKind::Paragraph,
            gap_before: Gap::Blank,
            markdown: "The text.".to_string(),
            gate: Some("login".to_string()),
            origin: Origin::Agent {
                name: "nova".to_string(),
                workspace: "ws-one".to_string(),
                branch: "feature/x".to_string(),
            },
            created_at: "2026-11-26T10:00:00Z".to_string(),
            updated_at: "2026-11-26T10:00:00Z".to_string(),
        };
        keeps_json_form(block);

        let relation = Relation {
            from: ItemId(7),
            type_: RelationType("has-plan".to_string()),
            to: ItemId(9),
        };
        assert_eq!(
            serde_json::to_value(&relation).unwrap(),
            json!({ "from": 7, "type": "has-plan", "to": 9 })
        );
        keeps_json_form(relation);

        let identity = Identity {
            id: 1,
            name: "nova".to_string(),
            workspace: "ws-one".to_string(),
            project: Some("demo_web_app".to_string()),
            branch: Some("feature/x".to_string()),
            gate: Some("login".to_string()),
        };
        keeps_json_form(identity);
    }
}
