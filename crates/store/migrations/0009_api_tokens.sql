-- API tokens for automation, created and revoked in the web UI. Only the
-- token's SHA-256 is stored, as 64 lowercase hex digits, so the table cannot
-- be used to authenticate. `scopes` is a JSON array of scope names
-- (`read`, `metrics`). Times are microseconds since the Unix epoch;
-- `last_used_at` is NULL until the token is first used. Revoking deletes
-- the row.
CREATE TABLE api_tokens (
    id           INTEGER PRIMARY KEY,
    name         TEXT NOT NULL CHECK (trim(name) <> ''),
    hash         TEXT NOT NULL UNIQUE CHECK (length(hash) = 64 AND hash NOT GLOB '*[^0-9a-f]*'),
    scopes       TEXT NOT NULL CHECK (json_valid(scopes) AND json_type(scopes) = 'array'),
    created_at   INTEGER NOT NULL,
    last_used_at INTEGER
) STRICT;
