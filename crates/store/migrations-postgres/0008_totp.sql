-- The admin's optional TOTP second factor and its one-time recovery codes, as
-- in migrations/0008_totp.sql.

-- At most one row, for the one admin. `secret` is the raw shared key, which
-- the authenticator app holds too, so it cannot be hashed. `last_step` is the
-- newest 30-second time step a code was accepted for: a code is accepted only
-- for a later step, so none is accepted twice.
CREATE TABLE admin_totp (
    id        BIGINT PRIMARY KEY NOT NULL CHECK (id = 1) REFERENCES admin (id) ON DELETE CASCADE,
    secret    BYTEA NOT NULL CHECK (length(secret) >= 16),
    last_step BIGINT NOT NULL CHECK (last_step >= 0)
);

-- Each unused recovery code, as the lowercase hex SHA-256 of its normalized
-- text. Codes are 80 random bits, so a fast hash is enough. A code is deleted
-- when used.
CREATE TABLE totp_recovery_codes (
    hash TEXT PRIMARY KEY NOT NULL CHECK (length(hash) = 64)
);
