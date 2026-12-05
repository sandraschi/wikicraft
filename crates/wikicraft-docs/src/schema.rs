//! Schema of the space database (design section 7). The database only ever
//! exists in memory and inside `db.age`.

use rusqlite::Connection;

pub const SCHEMA_VERSION: u32 = 2;

pub const SCHEMA_V1: &str = "
CREATE TABLE meta (
    key   TEXT PRIMARY KEY,
    value BLOB NOT NULL
);
CREATE TABLE document (
    rowid         INTEGER PRIMARY KEY,
    id            TEXT NOT NULL UNIQUE,
    added_at      TEXT NOT NULL,
    added_by      TEXT NOT NULL,
    file_name     TEXT NOT NULL,
    mime          TEXT NOT NULL,
    size          INTEGER NOT NULL,
    keyed_hash    TEXT NOT NULL,
    blob          TEXT NOT NULL,
    pages         INTEGER,
    doc_type      TEXT,
    title         TEXT NOT NULL,
    owner         TEXT,
    issuer        TEXT,
    notes         TEXT NOT NULL DEFAULT '',
    folder        TEXT,
    inbox         INTEGER NOT NULL DEFAULT 1,
    doc_date      TEXT,
    text          TEXT NOT NULL DEFAULT '',
    text_source   TEXT,
    valid_from    TEXT,
    expires_on    TEXT,
    renew_on      TEXT,
    notice_period TEXT,
    notice_anchor TEXT,
    retain_until  TEXT
);
CREATE INDEX document_hash ON document(keyed_hash);
CREATE TABLE tag (
    doc_id TEXT NOT NULL REFERENCES document(id) ON DELETE CASCADE,
    tag    TEXT NOT NULL,
    PRIMARY KEY (doc_id, tag)
);
CREATE TABLE link (
    a    TEXT NOT NULL REFERENCES document(id) ON DELETE CASCADE,
    b    TEXT NOT NULL REFERENCES document(id) ON DELETE CASCADE,
    kind TEXT NOT NULL DEFAULT 'related',
    PRIMARY KEY (a, b, kind)
);
CREATE TABLE audit (
    seq     INTEGER PRIMARY KEY,
    at      TEXT NOT NULL,
    actor   TEXT NOT NULL,
    action  TEXT NOT NULL,
    doc_id  TEXT,
    granted INTEGER NOT NULL DEFAULT 1,
    detail  TEXT NOT NULL DEFAULT ''
);
-- remove_diacritics 2: OCR that loses an umlaut still matches (D0 results).
CREATE VIRTUAL TABLE document_fts USING fts5(
    title, issuer, notes, text, tags,
    tokenize = 'unicode61 remove_diacritics 2'
);
";

/// v2 (D3): repeating renewals (an annual Hauptfälligkeit) and a flag for a
/// retention date the user set by hand (kept when the type changes).
pub const MIGRATE_V2: &str = "
ALTER TABLE document ADD COLUMN renew_every_months INTEGER;
ALTER TABLE document ADD COLUMN retain_manual INTEGER NOT NULL DEFAULT 0;
";

pub fn create(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(SCHEMA_V1)?;
    conn.execute_batch(MIGRATE_V2)?;
    conn.execute(
        "INSERT INTO meta(key, value) VALUES ('schema', ?1)",
        [SCHEMA_VERSION.to_string()],
    )?;
    Ok(())
}

/// The schema version stored in the database.
pub fn version(conn: &Connection) -> rusqlite::Result<u32> {
    let v: String = conn.query_row("SELECT value FROM meta WHERE key = 'schema'", [], |r| {
        // Stored as text; older rows may be a blob.
        r.get::<_, String>(0).or_else(|_| {
            r.get::<_, Vec<u8>>(0)
                .map(|b| String::from_utf8_lossy(&b).into_owned())
        })
    })?;
    Ok(v.trim().parse().unwrap_or(1))
}

/// Bring an older database up to [`SCHEMA_VERSION`]. Returns true when it changed.
pub fn migrate(conn: &Connection) -> rusqlite::Result<bool> {
    let v = version(conn)?;
    if v >= SCHEMA_VERSION {
        return Ok(false);
    }
    if v < 2 {
        conn.execute_batch(MIGRATE_V2)?;
    }
    conn.execute(
        "UPDATE meta SET value = ?1 WHERE key = 'schema'",
        [SCHEMA_VERSION.to_string()],
    )?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// A space created before D3 (schema 1) gains the new columns on open.
    #[test]
    fn version_1_databases_are_upgraded() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA_V1).unwrap();
        conn.execute("INSERT INTO meta(key, value) VALUES ('schema', '1')", [])
            .unwrap();
        assert_eq!(version(&conn).unwrap(), 1);
        assert!(migrate(&conn).unwrap());
        assert_eq!(version(&conn).unwrap(), SCHEMA_VERSION);
        let cols: Vec<String> = conn
            .prepare("SELECT name FROM pragma_table_info('document')")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(cols.contains(&"renew_every_months".to_string()));
        assert!(cols.contains(&"retain_manual".to_string()));
        assert!(!migrate(&conn).unwrap(), "second run changes nothing");
    }
}
