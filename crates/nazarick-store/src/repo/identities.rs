//! The repository of the identities: the table `identities`.
//!
//! An identity is one caller: the human identity (id 1, the workspace `host`), or an agent.
//! The column `token_hash` has the SHA-256 of the token of an agent. The human identity has no
//! token: its `token_hash` is 32 random bytes that no token can give (a placeholder, because
//! the column cannot be `null`).

use nazarick_core::error::{Error, Result};
use nazarick_core::model::Identity;
use nazarick_core::time::now_rfc3339;
use rusqlite::{Connection, Row, Transaction, params};

use crate::error_map::{SqlResultExt, optional};

/// The id of the human identity.
pub const HUMAN_ID: i64 = 1;

/// The workspace of the human identity: the person at the machine that has the database.
pub const HUMAN_WORKSPACE: &str = "host";

/// The columns of an identity, with the label of its gate, in the order of
/// [`identity_from_row`].
const COLUMNS: &str = "i.id, i.name, i.workspace, i.project, i.branch, g.label";

/// The tables of a query of identities.
const FROM: &str = "FROM identities i LEFT JOIN gates g ON g.id = i.gate_id";

/// The number of bytes of the hash of a token.
const HASH_LEN: usize = 32;

/// The identity of one row of [`COLUMNS`].
fn identity_from_row(row: &Row<'_>) -> rusqlite::Result<Identity> {
    Ok(Identity {
        id: row.get(0)?,
        name: row.get(1)?,
        workspace: row.get(2)?,
        project: row.get(3)?,
        branch: row.get(4)?,
        gate: row.get(5)?,
    })
}

/// The identity with the id that the last insert made.
fn inserted(tx: &Transaction<'_>, id: i64) -> Result<Identity> {
    get(tx, id)?
        .ok_or_else(|| Error::internal(format!("The identity {id} is missing after its insert")))
}

/// Makes sure that the human identity exists, and returns its id (1).
///
/// The human identity has the id [`HUMAN_ID`], the workspace [`HUMAN_WORKSPACE`], no project,
/// no branch and no gate. When the row exists and its name differs from `name`, the function
/// changes the name: the human is the person at the machine that has the database, and the OS
/// user name can change. A row that agrees with `name` does not change.
pub fn ensure_human(tx: &Transaction<'_>, name: &str) -> Result<i64> {
    let current = optional(tx.query_row(
        "SELECT name FROM identities WHERE id = ?1",
        params![HUMAN_ID],
        |row| row.get::<_, String>(0),
    ))?;
    match current {
        None => {
            let mut token_hash = [0u8; HASH_LEN];
            getrandom::fill(&mut token_hash).map_err(Error::internal)?;
            let now = now_rfc3339();
            tx.execute(
                "INSERT INTO identities (id, name, workspace, project, branch, gate_id, created_at, last_used_at, released_at, token_hash)
                 VALUES (?1, ?2, ?3, NULL, NULL, NULL, ?4, ?4, NULL, ?5)",
                params![HUMAN_ID, name, HUMAN_WORKSPACE, now, token_hash.to_vec()],
            )
            .internal()?;
        }
        Some(current) if current != name => {
            tx.execute(
                "UPDATE identities SET name = ?1 WHERE id = ?2",
                params![name, HUMAN_ID],
            )
            .internal()?;
        }
        Some(_) => {}
    }
    Ok(HUMAN_ID)
}

/// An identity before its insert. `now` is the time of the creation and of the last use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewIdentity {
    /// The name of the agent.
    pub name: String,
    /// The workspace.
    pub workspace: String,
    /// The name of the project, or `None`.
    pub project: Option<String>,
    /// The branch, or `None`.
    pub branch: Option<String>,
    /// The gate that the identity picked, or `None`.
    pub gate_id: Option<i64>,
    /// The SHA-256 of the token.
    pub token_hash: Vec<u8>,
    /// The time of the insert.
    pub now: String,
}

/// An identity with the full hash of its token, for the constant-time compare, and the
/// times that decide whether its token is valid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityRow {
    /// The identity.
    pub identity: Identity,
    /// The SHA-256 of the token.
    pub token_hash: Vec<u8>,
    /// The time of the last use of the token.
    pub last_used_at: String,
    /// The time of the release of the identity, or `None`.
    pub released_at: Option<String>,
}

/// Inserts an identity and returns it.
pub fn insert(tx: &Transaction<'_>, new: NewIdentity) -> Result<Identity> {
    tx.execute(
        "INSERT INTO identities (name, workspace, project, branch, gate_id, created_at, last_used_at, released_at, token_hash)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, NULL, ?7)",
        params![
            new.name,
            new.workspace,
            new.project,
            new.branch,
            new.gate_id,
            new.now,
            new.token_hash,
        ],
    )
    .internal()?;
    inserted(tx, tx.last_insert_rowid())
}

/// The identity with the id `id`, or `None` when the database does not have it.
pub fn get(conn: &Connection, id: i64) -> Result<Option<Identity>> {
    optional(conn.query_row(
        &format!("SELECT {COLUMNS} {FROM} WHERE i.id = ?1"),
        params![id],
        identity_from_row,
    ))
}

/// The identities with the name `name`, in the order of the ids.
pub fn find_by_name(conn: &Connection, name: &str) -> Result<Vec<Identity>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLUMNS} {FROM} WHERE i.name = ?1 ORDER BY i.id"
        ))
        .internal()?;
    let rows = stmt
        .query_map(params![name], identity_from_row)
        .internal()?;
    let mut identities = Vec::new();
    for row in rows {
        identities.push(row.internal()?);
    }
    Ok(identities)
}

/// The identities whose hash of the token starts with `prefix`, with the full hash of each.
///
/// The table has few rows (one for each agent), thus the query reads each row. An empty prefix
/// gives no identity.
pub fn find_by_hash_prefix(conn: &Connection, prefix: &[u8]) -> Result<Vec<IdentityRow>> {
    if prefix.is_empty() {
        return Ok(Vec::new());
    }
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLUMNS}, i.token_hash, i.last_used_at, i.released_at {FROM}
             WHERE substr(i.token_hash, 1, ?1) = ?2 ORDER BY i.id"
        ))
        .internal()?;
    let row = |row: &Row<'_>| -> rusqlite::Result<IdentityRow> {
        Ok(IdentityRow {
            identity: identity_from_row(row)?,
            token_hash: row.get(6)?,
            last_used_at: row.get(7)?,
            released_at: row.get(8)?,
        })
    };
    let rows = stmt
        .query_map(params![prefix.len() as i64, prefix.to_vec()], row)
        .internal()?;
    let mut identities = Vec::new();
    for row in rows {
        identities.push(row.internal()?);
    }
    Ok(identities)
}

/// Sets the time of the last use of the identity to `now`.
pub fn touch(conn: &Connection, id: i64, now: &str) -> Result<()> {
    conn.execute(
        "UPDATE identities SET last_used_at = ?1 WHERE id = ?2",
        params![now, id],
    )
    .internal()?;
    Ok(())
}

/// Sets the time of the release of the identity to `now`.
pub fn release(tx: &Transaction<'_>, id: i64, now: &str) -> Result<()> {
    tx.execute(
        "UPDATE identities SET released_at = ?1 WHERE id = ?2",
        params![now, id],
    )
    .internal()?;
    Ok(())
}

/// Releases each identity with the name `name` that has no time of release, and returns their
/// number. An identity that is already released keeps its time of release.
pub fn release_by_name(tx: &Transaction<'_>, name: &str, now: &str) -> Result<usize> {
    tx.execute(
        "UPDATE identities SET released_at = ?1 WHERE name = ?2 AND released_at IS NULL",
        params![now, name],
    )
    .internal()
}

/// The identities with the name `name` that have no time of release, in the order of the ids.
/// The human identity ([`HUMAN_ID`]) is never in the result, whatever its name.
pub fn unreleased_by_name(conn: &Connection, name: &str) -> Result<Vec<Identity>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLUMNS} {FROM}
             WHERE i.name = ?1 AND i.released_at IS NULL AND i.id != ?2 ORDER BY i.id"
        ))
        .internal()?;
    let rows = stmt
        .query_map(params![name, HUMAN_ID], identity_from_row)
        .internal()?;
    let mut identities = Vec::new();
    for row in rows {
        identities.push(row.internal()?);
    }
    Ok(identities)
}

/// The identities that picked the gate `gate_id`, in the order of the ids.
pub fn by_gate(conn: &Connection, gate_id: i64) -> Result<Vec<Identity>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLUMNS} {FROM} WHERE i.gate_id = ?1 ORDER BY i.id"
        ))
        .internal()?;
    let rows = stmt
        .query_map(params![gate_id], identity_from_row)
        .internal()?;
    let mut identities = Vec::new();
    for row in rows {
        identities.push(row.internal()?);
    }
    Ok(identities)
}
