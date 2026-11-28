-- The initial schema. Times are microseconds since the Unix epoch (UTC);
-- durations are microseconds. A health is its name plus `attempt`, which is
-- the retry count for `pending` and zero for every other health.

CREATE TABLE monitors (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL UNIQUE CHECK (trim(name) <> ''),
    interval   TEXT NOT NULL,
    retries    INTEGER NOT NULL CHECK (retries BETWEEN 0 AND 255),
    labels     TEXT NOT NULL CHECK (json_valid(labels)),
    source     TEXT NOT NULL CHECK (source IN ('file', 'ui')),
    check_json TEXT NOT NULL CHECK (json_valid(check_json))
) STRICT;

CREATE TABLE beats (
    id              INTEGER PRIMARY KEY,
    monitor_id      TEXT NOT NULL REFERENCES monitors (id) ON DELETE CASCADE,
    at              INTEGER NOT NULL,
    -- NULL when the check passed, the reason when it failed.
    message         TEXT,
    latency_us      INTEGER CHECK (latency_us >= 0),
    cert_expires_at INTEGER,
    health          TEXT NOT NULL
        CHECK (health IN ('up', 'down', 'pending', 'maintenance', 'paused')),
    attempt         INTEGER NOT NULL DEFAULT 0
        CHECK (attempt BETWEEN 0 AND 255 AND (health = 'pending') = (attempt > 0))
) STRICT;

CREATE INDEX beats_monitor_at ON beats (monitor_id, at);

-- The current health of each monitor, so a restart resumes where it left off.
CREATE TABLE monitor_state (
    monitor_id TEXT PRIMARY KEY NOT NULL REFERENCES monitors (id) ON DELETE CASCADE,
    health     TEXT NOT NULL
        CHECK (health IN ('up', 'down', 'pending', 'maintenance', 'paused')),
    attempt    INTEGER NOT NULL DEFAULT 0
        CHECK (attempt BETWEEN 0 AND 255 AND (health = 'pending') = (attempt > 0))
) STRICT;

-- Rollups of beats per minute, hour and day. `bucket` is the start of the
-- bucket. The counts are beats by health; `latency` is the JSON of core's
-- latency aggregate for the bucket (its count, sum and histogram), since a
-- p95 cannot be merged from p95s. The jobs that fill these come later.
CREATE TABLE rollup_minutely (
    monitor_id  TEXT NOT NULL REFERENCES monitors (id) ON DELETE CASCADE,
    bucket      INTEGER NOT NULL,
    up          INTEGER NOT NULL DEFAULT 0 CHECK (up >= 0),
    down        INTEGER NOT NULL DEFAULT 0 CHECK (down >= 0),
    pending     INTEGER NOT NULL DEFAULT 0 CHECK (pending >= 0),
    maintenance INTEGER NOT NULL DEFAULT 0 CHECK (maintenance >= 0),
    latency     TEXT NOT NULL CHECK (json_valid(latency)),
    PRIMARY KEY (monitor_id, bucket)
) STRICT, WITHOUT ROWID;

CREATE TABLE rollup_hourly (
    monitor_id  TEXT NOT NULL REFERENCES monitors (id) ON DELETE CASCADE,
    bucket      INTEGER NOT NULL,
    up          INTEGER NOT NULL DEFAULT 0 CHECK (up >= 0),
    down        INTEGER NOT NULL DEFAULT 0 CHECK (down >= 0),
    pending     INTEGER NOT NULL DEFAULT 0 CHECK (pending >= 0),
    maintenance INTEGER NOT NULL DEFAULT 0 CHECK (maintenance >= 0),
    latency     TEXT NOT NULL CHECK (json_valid(latency)),
    PRIMARY KEY (monitor_id, bucket)
) STRICT, WITHOUT ROWID;

CREATE TABLE rollup_daily (
    monitor_id  TEXT NOT NULL REFERENCES monitors (id) ON DELETE CASCADE,
    bucket      INTEGER NOT NULL,
    up          INTEGER NOT NULL DEFAULT 0 CHECK (up >= 0),
    down        INTEGER NOT NULL DEFAULT 0 CHECK (down >= 0),
    pending     INTEGER NOT NULL DEFAULT 0 CHECK (pending >= 0),
    maintenance INTEGER NOT NULL DEFAULT 0 CHECK (maintenance >= 0),
    latency     TEXT NOT NULL CHECK (json_valid(latency)),
    PRIMARY KEY (monitor_id, bucket)
) STRICT, WITHOUT ROWID;
