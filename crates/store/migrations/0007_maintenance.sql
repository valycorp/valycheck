-- Maintenance windows added in the web UI: one-off, from `starts_at` until
-- `ends_at` (microseconds since the Unix epoch). Windows declared in
-- valycheck.toml are not stored. `matchers` is a JSON array of label matcher
-- strings (`team="db"`), parsed when read; an empty array covers every
-- monitor.
CREATE TABLE maintenance_windows (
    id        INTEGER PRIMARY KEY,
    name      TEXT NOT NULL CHECK (name <> ''),
    matchers  TEXT NOT NULL CHECK (json_valid(matchers) AND json_type(matchers) = 'array'),
    starts_at INTEGER NOT NULL,
    ends_at   INTEGER NOT NULL CHECK (ends_at > starts_at)
) STRICT;
