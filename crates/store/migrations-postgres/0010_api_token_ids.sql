-- Nothing to do: migrations/0010_api_token_ids.sql makes SQLite stop reusing
-- revoked token ids, and a Postgres identity column never reuses them. Kept
-- so both backends have the same migrations.
SELECT 1;
