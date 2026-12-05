//! Schema of the space database (design section 7). The database only ever
//! exists in memory and inside `db.age`.

use rusqlite::Connection;

pub const SCHEMA_VERSION: u32 = 1;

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

pub fn create(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(SCHEMA_V1)?;
    conn.execute(
        "INSERT INTO meta(key, value) VALUES ('schema', ?1)",
        [SCHEMA_VERSION.to_string()],
    )?;
    Ok(())
}
