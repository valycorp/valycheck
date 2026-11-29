-- Reshapes the rollup tables to core's `Rollup`, which 0001 predates: uptime
-- counts check verdicts (a pending failure is down) and keeps maintenance and
-- paused beats apart as `excluded`, and a bucket needs its latency sum for
-- the mean. `latency` is the JSON array of the histogram's bucket counts
-- (`LatencyHistogram::counts`). Nothing filled the old tables, so they are
-- dropped and recreated.
DROP TABLE rollup_minutely;
DROP TABLE rollup_hourly;
DROP TABLE rollup_daily;

CREATE TABLE rollup_minutely (
    monitor_id       TEXT NOT NULL REFERENCES monitors (id) ON DELETE CASCADE,
    bucket           INTEGER NOT NULL,
    up               INTEGER NOT NULL CHECK (up >= 0),
    down             INTEGER NOT NULL CHECK (down >= 0),
    excluded         INTEGER NOT NULL CHECK (excluded >= 0),
    latency_total_us INTEGER NOT NULL CHECK (latency_total_us >= 0),
    latency          TEXT NOT NULL CHECK (json_valid(latency) AND json_type(latency) = 'array'),
    PRIMARY KEY (monitor_id, bucket)
) STRICT, WITHOUT ROWID;

CREATE TABLE rollup_hourly (
    monitor_id       TEXT NOT NULL REFERENCES monitors (id) ON DELETE CASCADE,
    bucket           INTEGER NOT NULL,
    up               INTEGER NOT NULL CHECK (up >= 0),
    down             INTEGER NOT NULL CHECK (down >= 0),
    excluded         INTEGER NOT NULL CHECK (excluded >= 0),
    latency_total_us INTEGER NOT NULL CHECK (latency_total_us >= 0),
    latency          TEXT NOT NULL CHECK (json_valid(latency) AND json_type(latency) = 'array'),
    PRIMARY KEY (monitor_id, bucket)
) STRICT, WITHOUT ROWID;

CREATE TABLE rollup_daily (
    monitor_id       TEXT NOT NULL REFERENCES monitors (id) ON DELETE CASCADE,
    bucket           INTEGER NOT NULL,
    up               INTEGER NOT NULL CHECK (up >= 0),
    down             INTEGER NOT NULL CHECK (down >= 0),
    excluded         INTEGER NOT NULL CHECK (excluded >= 0),
    latency_total_us INTEGER NOT NULL CHECK (latency_total_us >= 0),
    latency          TEXT NOT NULL CHECK (json_valid(latency) AND json_type(latency) = 'array'),
    PRIMARY KEY (monitor_id, bucket)
) STRICT, WITHOUT ROWID;

-- The jobs read and prune by time across every monitor.
CREATE INDEX beats_at ON beats (at);
CREATE INDEX rollup_minutely_bucket ON rollup_minutely (bucket);
CREATE INDEX rollup_hourly_bucket ON rollup_hourly (bucket);
CREATE INDEX rollup_daily_bucket ON rollup_daily (bucket);

-- How far each level is rolled up: every bucket that starts before `through`
-- is final. The job resumes from here.
CREATE TABLE rollup_watermarks (
    level   TEXT PRIMARY KEY NOT NULL CHECK (level IN ('minutely', 'hourly', 'daily')),
    through INTEGER NOT NULL
) STRICT;
