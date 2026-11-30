-- Rollups of beats per minute, hour and day, as migrations/0002_rollups.sql
-- leaves them on SQLite. `bucket` is the start of the bucket; uptime counts
-- check verdicts and keeps maintenance and paused beats apart as `excluded`;
-- `latency` is the JSON array of the histogram's bucket counts.
CREATE TABLE rollup_minutely (
    monitor_id       TEXT NOT NULL REFERENCES monitors (id) ON DELETE CASCADE,
    bucket           BIGINT NOT NULL,
    up               BIGINT NOT NULL CHECK (up >= 0),
    down             BIGINT NOT NULL CHECK (down >= 0),
    excluded         BIGINT NOT NULL CHECK (excluded >= 0),
    latency_total_us BIGINT NOT NULL CHECK (latency_total_us >= 0),
    latency          TEXT NOT NULL CHECK (json_typeof(latency::json) = 'array'),
    PRIMARY KEY (monitor_id, bucket)
);

CREATE TABLE rollup_hourly (
    monitor_id       TEXT NOT NULL REFERENCES monitors (id) ON DELETE CASCADE,
    bucket           BIGINT NOT NULL,
    up               BIGINT NOT NULL CHECK (up >= 0),
    down             BIGINT NOT NULL CHECK (down >= 0),
    excluded         BIGINT NOT NULL CHECK (excluded >= 0),
    latency_total_us BIGINT NOT NULL CHECK (latency_total_us >= 0),
    latency          TEXT NOT NULL CHECK (json_typeof(latency::json) = 'array'),
    PRIMARY KEY (monitor_id, bucket)
);

CREATE TABLE rollup_daily (
    monitor_id       TEXT NOT NULL REFERENCES monitors (id) ON DELETE CASCADE,
    bucket           BIGINT NOT NULL,
    up               BIGINT NOT NULL CHECK (up >= 0),
    down             BIGINT NOT NULL CHECK (down >= 0),
    excluded         BIGINT NOT NULL CHECK (excluded >= 0),
    latency_total_us BIGINT NOT NULL CHECK (latency_total_us >= 0),
    latency          TEXT NOT NULL CHECK (json_typeof(latency::json) = 'array'),
    PRIMARY KEY (monitor_id, bucket)
);

-- The jobs read and prune by time across every monitor.
CREATE INDEX beats_at ON beats (at);
CREATE INDEX rollup_minutely_bucket ON rollup_minutely (bucket);
CREATE INDEX rollup_hourly_bucket ON rollup_hourly (bucket);
CREATE INDEX rollup_daily_bucket ON rollup_daily (bucket);

-- How far each level is rolled up: every bucket that starts before `through`
-- is final. The job resumes from here.
CREATE TABLE rollup_watermarks (
    level   TEXT PRIMARY KEY NOT NULL CHECK (level IN ('minutely', 'hourly', 'daily')),
    through BIGINT NOT NULL
);
