-- Nothing to do: migrations/0011_window_ids.sql makes SQLite stop reusing
-- the ids of deleted maintenance windows, and a Postgres identity column
-- never reuses them. Kept so both backends have the same migrations.
SELECT 1;
