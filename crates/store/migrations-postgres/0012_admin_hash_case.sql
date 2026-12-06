-- Nothing to do: migrations/0012_admin_hash_case.sql makes SQLite's check
-- on the admin's password hash case sensitive, and Postgres LIKE already is,
-- so 0003_auth.sql's check refuses `$ARGON2ID$...` here. Kept so both
-- backends have the same migrations.
SELECT 1;
