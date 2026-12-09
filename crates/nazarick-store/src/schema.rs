//! The SQL of each version of the schema, as constants.
//!
//! Each version of the schema is the script of one migration. [`crate::migrate`] applies the
//! scripts in the order of the versions.

/// The SQL of version 1: the complete schema of the plan of phase 2.
///
/// The tables have the groups of the plan:
///
/// - the versions of the schema: `schema_migrations`;
/// - the gates and the identities: `gates`, `identities`;
/// - the items: `items`, `item_tags`, `import_keys`;
/// - the relations: `relations`, and `dangling_relations` (a relation to an item that the
///   database does not have, FR-46);
/// - the blocks: `blocks`;
/// - the history: `transactions`, `history`;
/// - the index of the search: `fts_words`, `fts_trigram`, `vocab`, `vocab_stems`,
///   `block_mentions`, `item_mentions`.
///
/// `items.id` and `gates.id` use `AUTOINCREMENT`: SQLite does not use an id again after
/// `purge` (FR-3). `fts_words` and `fts_trigram` use the rowid of the block.
pub const V1: &str = r#"
CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL);

CREATE TABLE gates (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  label TEXT NOT NULL UNIQUE,
  state TEXT NOT NULL CHECK (state IN ('open', 'released', 'discarded', 'merged')),
  created_at TEXT NOT NULL,
  closed_at TEXT);

CREATE TABLE identities (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  workspace TEXT NOT NULL,
  project TEXT,
  branch TEXT,
  gate_id INTEGER REFERENCES gates(id),
  created_at TEXT NOT NULL,
  last_used_at TEXT NOT NULL,
  released_at TEXT,
  token_hash BLOB NOT NULL UNIQUE);

CREATE TABLE items (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  kind TEXT NOT NULL,
  slug TEXT NOT NULL,
  title TEXT NOT NULL,
  project TEXT,
  status TEXT NOT NULL,
  fields TEXT NOT NULL DEFAULT '{}',
  source TEXT,
  version INTEGER NOT NULL DEFAULT 1,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  deleted_at TEXT);
CREATE UNIQUE INDEX items_kind_slug ON items(kind, slug);
CREATE INDEX items_kind_status ON items(kind, status);
CREATE INDEX items_project ON items(project);
CREATE INDEX items_updated ON items(updated_at);
CREATE INDEX items_ticket_key  ON items(json_extract(fields, '$.key'))    WHERE kind = 'ticket';
CREATE INDEX items_branch_name ON items(json_extract(fields, '$.name'))   WHERE kind = 'branch';
CREATE INDEX items_pr_number   ON items(json_extract(fields, '$.number')) WHERE kind = 'pr';
CREATE INDEX items_pr_url      ON items(json_extract(fields, '$.url'))    WHERE kind = 'pr';
CREATE INDEX items_doc_url     ON items(json_extract(fields, '$.url'))    WHERE kind = 'doc';

CREATE TABLE item_tags (
  item_id INTEGER NOT NULL REFERENCES items(id),
  tag TEXT NOT NULL,
  PRIMARY KEY (item_id, tag));
CREATE INDEX item_tags_tag ON item_tags(tag, item_id);

CREATE TABLE import_keys (
  source TEXT NOT NULL,
  key TEXT NOT NULL,
  item_id INTEGER NOT NULL REFERENCES items(id),
  hash TEXT,
  PRIMARY KEY (source, key));

-- A relation to an item that the database does not have (FR-46). No foreign key on to_item.
CREATE TABLE dangling_relations (
  from_item INTEGER NOT NULL REFERENCES items(id),
  type TEXT NOT NULL,
  to_item INTEGER NOT NULL,
  PRIMARY KEY (from_item, type, to_item));

CREATE TABLE blocks (
  id TEXT PRIMARY KEY,
  item_id INTEGER NOT NULL REFERENCES items(id),
  position INTEGER NOT NULL,
  kind TEXT NOT NULL,
  gap_before TEXT NOT NULL CHECK (gap_before IN ('newline', 'blank', 'quote')),
  markdown TEXT NOT NULL,
  gate_id INTEGER REFERENCES gates(id),
  origin TEXT NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL);
CREATE UNIQUE INDEX blocks_item_position ON blocks(item_id, position);
CREATE INDEX blocks_gate ON blocks(gate_id);

CREATE TABLE relations (
  from_item INTEGER NOT NULL REFERENCES items(id),
  type TEXT NOT NULL,
  to_item INTEGER NOT NULL REFERENCES items(id),
  created_at TEXT NOT NULL,
  PRIMARY KEY (from_item, type, to_item));
CREATE INDEX relations_to ON relations(to_item, type);

CREATE TABLE transactions (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  at TEXT NOT NULL,
  identity_id INTEGER NOT NULL REFERENCES identities(id));

-- `ref_seq` of an undo entry: the seq of the entry that it reverses.
CREATE TABLE history (
  id INTEGER PRIMARY KEY,
  seq INTEGER NOT NULL REFERENCES transactions(seq),
  item_id INTEGER REFERENCES items(id),
  block_id TEXT,
  operation TEXT NOT NULL,
  before TEXT,
  after TEXT,
  ref_seq INTEGER);
CREATE INDEX history_item ON history(item_id, id);
CREATE INDEX history_seq ON history(seq, id);
CREATE INDEX history_block ON history(block_id, id);

CREATE VIRTUAL TABLE fts_words USING fts5(
  title, meta_high, meta_low, body, stems, identifiers, block_id UNINDEXED, tokenize = 'unicode61');
CREATE VIRTUAL TABLE fts_trigram USING fts5(
  title, meta_high, meta_low, body, block_id UNINDEXED, tokenize = 'trigram');

CREATE TABLE vocab (term TEXT PRIMARY KEY, df INTEGER NOT NULL);
CREATE TABLE vocab_stems (stem TEXT PRIMARY KEY, df INTEGER NOT NULL);

CREATE TABLE block_mentions (
  mention TEXT NOT NULL,
  block_id TEXT NOT NULL,
  PRIMARY KEY (mention, block_id));
CREATE TABLE item_mentions (
  mention TEXT NOT NULL,
  item_id INTEGER NOT NULL REFERENCES items(id),
  PRIMARY KEY (mention, item_id));
"#;

/// The SQL of version 2: the count of the tokens of each item.
///
/// The column `items.token_count` is the number of the tokens of the page of the item in the
/// format `markdown` of `get_item`. The store sets it after each write that changes the
/// Markdown of a block (`crate::repo::blocks::refresh_token_count`). The migration fills it
/// for the items that are in the database. The default is 0: an insert with SQL that does
/// not name the column stays valid. The migration changes no `version` and no `updated_at`.
pub const V2: &str = r#"
ALTER TABLE items ADD COLUMN token_count INTEGER NOT NULL DEFAULT 0;
"#;

/// The SQL of version 3: the slug of an item is unique in one scope, not in one kind.
///
/// A scope is a project, or the set of the items that have no project. The unique index
/// `items_slug_project` replaces `items_kind_slug`. The column `slug` is the first column
/// of the index, thus a lookup by a slug uses the index. `COALESCE` is necessary: SQLite
/// accepts two `NULL` in a unique index, and the items that have no project must keep one
/// slug only.
pub const V3: &str = r#"
DROP INDEX items_kind_slug;
CREATE UNIQUE INDEX items_slug_project ON items(slug, COALESCE(project, ''));
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error_map::SqlResultExt;
    use rusqlite::Connection;

    #[test]
    fn the_schema_creates_each_table_and_index_of_the_plan() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        conn.execute_batch(V1).unwrap();

        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' ORDER BY name")
            .unwrap();
        let names: Vec<String> = stmt
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();

        for expected in [
            "schema_migrations",
            "gates",
            "identities",
            "items",
            "items_kind_slug",
            "items_kind_status",
            "items_project",
            "items_updated",
            "items_ticket_key",
            "items_branch_name",
            "items_pr_number",
            "items_pr_url",
            "items_doc_url",
            "item_tags",
            "item_tags_tag",
            "import_keys",
            "dangling_relations",
            "blocks",
            "blocks_item_position",
            "blocks_gate",
            "relations",
            "relations_to",
            "transactions",
            "history",
            "history_item",
            "history_seq",
            "history_block",
            "fts_words",
            "fts_trigram",
            "vocab",
            "vocab_stems",
            "block_mentions",
            "item_mentions",
        ] {
            assert!(
                names.iter().any(|name| name == expected),
                "{expected} is missing"
            );
        }

        // The tables of the full-text search have the tokenizer of the plan.
        let words: String = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE name = 'fts_words'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(words.contains("tokenize = 'unicode61'"), "{words}");
        let trigram: String = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE name = 'fts_trigram'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(trigram.contains("tokenize = 'trigram'"), "{trigram}");

        // The two tables with AUTOINCREMENT have their sequence table.
        let autoincrement: i64 = conn
            .query_row("SELECT COUNT(*) FROM sqlite_sequence", [], |row| row.get(0))
            .unwrap();
        assert_eq!(autoincrement, 0);
        let sql: String = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE name = 'items'",
                [],
                |row| row.get(0),
            )
            .internal()
            .unwrap();
        assert!(sql.contains("AUTOINCREMENT"), "{sql}");
    }
}
