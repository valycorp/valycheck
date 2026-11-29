-- The single admin account and the login sessions.

-- At most one row: `id` can only be 1. The password is an argon2id PHC
-- string, hashed by the web crate.
CREATE TABLE admin (
    id            INTEGER PRIMARY KEY NOT NULL CHECK (id = 1),
    username      TEXT NOT NULL CHECK (trim(username) <> ''),
    password_hash TEXT NOT NULL CHECK (password_hash LIKE '$argon2id$%')
) STRICT;

-- The table tower-sessions' SQLite store reads and writes, under the name it
-- expects, so `SqliteStore::migrate` is never needed. `data` is the
-- MessagePack-encoded session record; `expiry_date` is the text sqlx encodes
-- an `OffsetDateTime` as (UTC, so it orders as text).
CREATE TABLE tower_sessions (
    id          TEXT PRIMARY KEY NOT NULL,
    data        BLOB NOT NULL,
    expiry_date TEXT NOT NULL
) STRICT;
