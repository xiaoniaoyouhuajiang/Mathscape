BEGIN IMMEDIATE;

INSERT INTO schema_migrations(version, name)
VALUES (31, 'curation_v1');

-- Curation (docs/proposals/inquiry-curation-v0.1.md): a request names what a
-- curation round may read (directories, URLs / search topics, network);
-- the user approves it (or it is auto-approved inside a still-valid grant);
-- the round only proposes items; Desktop imports the ones the user picks.
CREATE TABLE curation_requests (
    request_id       TEXT PRIMARY KEY NOT NULL,
    investigation_id TEXT NOT NULL,
    inquiry_id       TEXT REFERENCES inquiries(inquiry_id) ON DELETE RESTRICT,
    origin           TEXT NOT NULL CHECK (origin IN ('user', 'agent')),
    roots_json       TEXT NOT NULL DEFAULT '[]',
    urls_json        TEXT NOT NULL DEFAULT '[]',
    queries_json     TEXT NOT NULL DEFAULT '[]',
    network          INTEGER NOT NULL CHECK (network IN (0, 1)),
    reason           TEXT NOT NULL,
    state            TEXT NOT NULL CHECK (state IN (
                         'pending', 'approved', 'declined', 'running',
                         'completed', 'failed', 'cancelled')),
    max_items        INTEGER,
    max_file_bytes   INTEGER,
    round_ref        TEXT,
    summary          TEXT,
    error            TEXT,
    requested_by     TEXT NOT NULL,
    created_at       TEXT NOT NULL,
    decided_at       TEXT,
    finished_at      TEXT
) STRICT;

CREATE INDEX idx_curation_requests_investigation
    ON curation_requests(investigation_id, created_at);

CREATE TABLE curation_items (
    item_id     TEXT PRIMARY KEY NOT NULL,
    request_id  TEXT NOT NULL REFERENCES curation_requests(request_id) ON DELETE CASCADE,
    ordinal     INTEGER NOT NULL,
    kind        TEXT NOT NULL CHECK (kind IN ('file', 'url')),
    locator     TEXT NOT NULL,
    media       TEXT NOT NULL CHECK (media IN ('markdown', 'pdf', 'text', 'web')),
    byte_size   INTEGER,
    reason      TEXT NOT NULL,
    focus       TEXT,
    state       TEXT NOT NULL CHECK (state IN ('proposed', 'imported', 'failed')),
    artifact_id TEXT,
    error       TEXT,
    created_at  TEXT NOT NULL,
    decided_at  TEXT
) STRICT;

CREATE INDEX idx_curation_items_request ON curation_items(request_id, ordinal);

-- Directory grants that outlive one round because the user chose
-- 「本问题」 as the grant scope; session grants live in Desktop memory.
CREATE TABLE curation_grants (
    grant_id         TEXT PRIMARY KEY NOT NULL,
    investigation_id TEXT NOT NULL,
    inquiry_id       TEXT NOT NULL REFERENCES inquiries(inquiry_id) ON DELETE RESTRICT,
    root             TEXT NOT NULL,
    network          INTEGER NOT NULL CHECK (network IN (0, 1)),
    granted_at       TEXT NOT NULL,
    revoked_at       TEXT
) STRICT;

CREATE UNIQUE INDEX idx_curation_grants_unique
    ON curation_grants(investigation_id, inquiry_id, root);

PRAGMA user_version = 31;

COMMIT;
