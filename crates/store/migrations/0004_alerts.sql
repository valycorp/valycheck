-- Alerts and the notification log, so a restart neither forgets an open
-- alert nor notifies about it again.
--
-- An alert row is one episode: a monitor down from `started_at` until
-- `ended_at` (NULL while firing). `fingerprint` is the hash of the labels
-- (a u64 stored as its two's-complement i64); a monitor's episodes share it,
-- and at most one of them is open. `labels` and `annotations` are JSON
-- objects of strings.
CREATE TABLE alerts (
    id          INTEGER PRIMARY KEY,
    monitor_id  TEXT NOT NULL REFERENCES monitors (id) ON DELETE CASCADE,
    fingerprint INTEGER NOT NULL,
    labels      TEXT NOT NULL CHECK (json_valid(labels) AND json_type(labels) = 'object'),
    annotations TEXT NOT NULL
        CHECK (json_valid(annotations) AND json_type(annotations) = 'object'),
    started_at  INTEGER NOT NULL,
    ended_at    INTEGER CHECK (ended_at >= started_at),
    UNIQUE (fingerprint, started_at)
) STRICT;

CREATE UNIQUE INDEX alerts_open ON alerts (fingerprint) WHERE ended_at IS NULL;
CREATE INDEX alerts_monitor ON alerts (monitor_id, started_at);

-- Every notification attempt: which receiver, for which group, the
-- fingerprints it reported firing and resolved (JSON arrays), and the error
-- when it failed (NULL when it was sent). The latest successful row of a
-- receiver and group is what the next notification is compared with.
CREATE TABLE notifications (
    id        INTEGER PRIMARY KEY,
    receiver  TEXT NOT NULL,
    group_key TEXT NOT NULL,
    at        INTEGER NOT NULL,
    firing    TEXT NOT NULL CHECK (json_valid(firing) AND json_type(firing) = 'array'),
    resolved  TEXT NOT NULL CHECK (json_valid(resolved) AND json_type(resolved) = 'array'),
    error     TEXT
) STRICT;

CREATE INDEX notifications_group ON notifications (receiver, group_key, id);
CREATE INDEX notifications_at ON notifications (at);
