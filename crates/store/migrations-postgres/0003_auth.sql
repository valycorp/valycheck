-- The single admin account and the login sessions.

-- At most one row: `id` can only be 1. The password is an argon2id PHC
-- string, hashed by the web crate.
CREATE TABLE admin (
    id            BIGINT PRIMARY KEY NOT NULL CHECK (id = 1),
    username      TEXT NOT NULL CHECK (trim(username) <> ''),
    password_hash TEXT NOT NULL CHECK (password_hash LIKE '$argon2id$%')
);

-- The table tower-sessions' Postgres store reads and writes, where it looks
-- by default (`"tower_sessions"."session"`) and as its own `migrate` would
-- create it, so that is never needed. `data` is the MessagePack-encoded
-- session record.
CREATE SCHEMA tower_sessions;

CREATE TABLE tower_sessions.session (
    id          TEXT PRIMARY KEY NOT NULL,
    data        BYTEA NOT NULL,
    expiry_date TIMESTAMPTZ NOT NULL
);
