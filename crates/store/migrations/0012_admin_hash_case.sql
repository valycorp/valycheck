-- The admin's password hash must start with a lowercase `$argon2id$`, as
-- the store checks. 0003_auth.sql tested it with LIKE, which ignores ASCII
-- case on SQLite, so the schema also took `$ARGON2ID$...`. GLOB is case
-- sensitive. SQLite cannot change a check, so the table is rebuilt.
--
-- Every row the old check took starts with `$argon2id$` in some case, so the
-- copy writes that prefix in lowercase: an admin hand-edited to an uppercase
-- one keeps its account rather than failing the migration, and so every
-- start.
--
-- Dropping `admin` deletes the row of `admin_totp` that references it (ON
-- DELETE CASCADE, and foreign keys are on), so that row is kept aside and
-- written back once the new `admin` holds the admin again.
CREATE TABLE admin_new (
    id            INTEGER PRIMARY KEY NOT NULL CHECK (id = 1),
    username      TEXT NOT NULL CHECK (trim(username) <> ''),
    password_hash TEXT NOT NULL CHECK (password_hash GLOB '$argon2id$*')
) STRICT;
INSERT INTO admin_new (id, username, password_hash)
    SELECT id, username, '$argon2id$' || substr(password_hash, 11) FROM admin;
CREATE TEMP TABLE admin_totp_kept AS SELECT id, secret, last_step FROM admin_totp;
DROP TABLE admin;
ALTER TABLE admin_new RENAME TO admin;
INSERT INTO admin_totp (id, secret, last_step)
    SELECT id, secret, last_step FROM admin_totp_kept;
DROP TABLE admin_totp_kept;
