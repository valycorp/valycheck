-- Deleted window ids are not reused, as in 0010_api_token_ids.sql. Without
-- AUTOINCREMENT, SQLite may give a new window the id of the newest deleted
-- one, and a delete form still open for the old window would then delete the
-- new one and end its maintenance early. SQLite cannot add AUTOINCREMENT to
-- a column, so the table is rebuilt; copying the rows also starts its
-- sequence at the highest id kept.
CREATE TABLE maintenance_windows_new (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    name      TEXT NOT NULL CHECK (name <> ''),
    matchers  TEXT NOT NULL CHECK (json_valid(matchers) AND json_type(matchers) = 'array'),
    starts_at INTEGER NOT NULL,
    ends_at   INTEGER NOT NULL CHECK (ends_at > starts_at)
) STRICT;
INSERT INTO maintenance_windows_new (id, name, matchers, starts_at, ends_at)
    SELECT id, name, matchers, starts_at, ends_at FROM maintenance_windows;
DROP TABLE maintenance_windows;
ALTER TABLE maintenance_windows_new RENAME TO maintenance_windows;
