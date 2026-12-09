//! The ids of the blocks: the generation of an id that the database does not have.

use nazarick_core::error::Result;
use nazarick_core::ids::new_block_id;
use nazarick_core::model::BlockId;
use rusqlite::{Connection, params};

use crate::error_map::SqlResultExt;

/// Reports that the id is in the table `blocks` or in the column `history.block_id`.
pub(crate) fn used(conn: &Connection, id: &str) -> Result<bool> {
    let in_blocks: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM blocks WHERE id = ?1)",
            params![id],
            |row| row.get(0),
        )
        .internal()?;
    if in_blocks {
        return Ok(true);
    }
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM history WHERE block_id = ?1)",
        params![id],
        |row| row.get(0),
    )
    .internal()
}

/// Draws the id of a new block (decision 14 of the grand plan).
///
/// The id agrees with `^[a-z][a-z0-9]{7}$`. The function tries again when the id is in the
/// table `blocks` or in the column `history.block_id`.
pub fn next_block_id(conn: &Connection) -> Result<BlockId> {
    new_block_id(|id| used(conn, id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazarick_core::error::Result;

    #[test]
    fn a_new_id_has_eight_characters_and_is_not_used() {
        let conn = open_schema();
        let id = next_block_id(&conn).unwrap();
        assert_eq!(id.as_str().len(), 8);
        assert!(id.as_str().as_bytes()[0].is_ascii_lowercase());
        assert!(!used(&conn, id.as_str()).unwrap());
    }

    /// A database with the schema and one item.
    fn open_schema() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(crate::schema::V1).unwrap();
        conn.execute_batch(
            "INSERT INTO gates (label, state, created_at) VALUES ('login', 'open', '2026-11-26T10:00:00.000Z');
             INSERT INTO identities (id, name, workspace, created_at, last_used_at, token_hash)
                 VALUES (1, 'ada', 'host', '2026-11-26T10:00:00.000Z', '2026-11-26T10:00:00.000Z', X'00');
             INSERT INTO items (kind, slug, title, status, created_at, updated_at)
                 VALUES ('task', 'a', 'A', 'Initial', '2026-11-26T10:00:00.000Z', '2026-11-26T10:00:00.000Z');",
        )
        .unwrap();
        conn
    }

    #[test]
    fn an_id_that_blocks_has_is_used() -> Result<()> {
        let conn = open_schema();
        conn.execute(
            "INSERT INTO blocks (id, item_id, position, kind, gap_before, markdown, gate_id, origin, created_at, updated_at)
             VALUES ('abcd1234', 1, 0, 'paragraph', 'newline', 'Text.', NULL, '{\"human\":true}', '2026-11-26T10:00:00.000Z', '2026-11-26T10:00:00.000Z')",
            [],
        )
        .unwrap();
        assert!(used(&conn, "abcd1234")?);
        assert!(!used(&conn, "zzzz9999")?);
        Ok(())
    }

    #[test]
    fn an_id_that_history_has_is_used() -> Result<()> {
        let conn = open_schema();
        conn.execute(
            "INSERT INTO transactions (seq, at, identity_id) VALUES (1, '2026-11-26T10:00:00.000Z', 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO history (seq, block_id, operation) VALUES (1, 'wxyz9876', 'block_insert')",
            [],
        )
        .unwrap();
        assert!(used(&conn, "wxyz9876")?);
        assert!(!used(&conn, "zzzz9999")?);
        Ok(())
    }
}
