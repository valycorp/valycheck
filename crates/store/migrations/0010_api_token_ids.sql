-- Revoked token ids are not reused. Without AUTOINCREMENT, SQLite may give a
-- new token the id of the newest revoked one, and a revoke form still open
-- for the old token would then delete the new one. SQLite cannot add
-- AUTOINCREMENT to a column, so the table is rebuilt; copying the rows also
-- starts its sequence at the highest id kept.
CREATE TABLE api_tokens_new (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    name         TEXT NOT NULL CHECK (trim(name) <> ''),
    hash         TEXT NOT NULL UNIQUE CHECK (length(hash) = 64 AND hash NOT GLOB '*[^0-9a-f]*'),
    scopes       TEXT NOT NULL CHECK (json_valid(scopes) AND json_type(scopes) = 'array'),
    created_at   INTEGER NOT NULL,
    last_used_at INTEGER
) STRICT;
INSERT INTO api_tokens_new (id, name, hash, scopes, created_at, last_used_at)
    SELECT id, name, hash, scopes, created_at, last_used_at FROM api_tokens;
DROP TABLE api_tokens;
ALTER TABLE api_tokens_new RENAME TO api_tokens;
